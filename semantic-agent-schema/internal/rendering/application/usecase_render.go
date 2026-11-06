package application

import (
	"context"
	"encoding/json"
	"errors"
	"path"
	"slices"
	"strings"

	"github.com/daidaiiro-519/daidaiiro/semantic-agent-schema/internal/authoring/domain"
)

// Render は、ユースケース「描画」。範囲のインスタンスを、デザインシステムで HTML にする。
// 担保：引数は機械的な検証（JSON Schema）、デザインシステムを契約のスキーマで、インスタンスを Concrete で検証するのは
// 機械的な検証（JSON Schema）、x-view でテンプレートを選ぶことと、テンプレートと JS が読む欄を Concrete とデザイントークンに
// 照らすことは機械的な検証（ドメインサービス「レンダラー」）、構文木を読むことと描画と書き出しは処理（アダプター）。
type Render struct {
	Documents      Documents
	Schemas        Schemas
	Validator      Validator
	Renderer       Renderer
	AbstractID     string // Abstract の $id
	DesignSystemID string // デザインシステムのスキーマ（design-system.schema.json）の $id
	DesignTokensID string // デザイントークンのスキーマ（design-tokens.schema.json）の $id
	// CatalogTemplate は、デザインシステムのカタログを描くテンプレートの中身。Semantic Agent Schema が持つ（バイナリに埋め込む）
	CatalogTemplate string
}

// RenderInput は、描画の引数。
type RenderInput struct {
	Paths        []domain.Path
	DesignSystem domain.Path
	Out          domain.Path // 書き出す先のディレクトリ
}

// Rendered は、書き出した HTML 1つ。元のインスタンスの path と、書き出した path を持つ。
type Rendered struct {
	Path, Out domain.Path
}

// Run は、デザインシステムとインスタンスを検証し、テンプレートを選んで、全部が描けてから書き出す。
// rejected のときは、1つも書き出さない。
func (u Render) Run(ctx context.Context, in RenderInput) ([]Rendered, error) {
	designSystem, err := u.designSystem(ctx, in.DesignSystem)
	if err != nil {
		return nil, err
	}
	pages := make([]domain.Page, 0, len(in.Paths))
	rendered := make([]Rendered, 0, len(in.Paths))
	var failures []error
	for _, p := range in.Paths {
		page, err := u.page(ctx, p, in.Out, designSystem)
		if err != nil {
			failures = append(failures, err)
			continue
		}
		pages = append(pages, page)
		rendered = append(rendered, Rendered{Path: p, Out: page.Out})
	}
	if err := errors.Join(failures...); err != nil {
		return nil, err
	}
	if err := overlaps(in, rendered); err != nil {
		return nil, err
	}
	if err := u.Renderer.Render(ctx, pages); err != nil {
		return nil, err
	}
	return rendered, nil
}

// designSystem は、デザインシステムを読み、契約のスキーマで検証して、テンプレートのファイルの中身と tokens を返す。
type designSystem struct {
	templates map[string]domain.Template
	tokens    any
}

// tokenSet は、読んで検証したデザイントークン。tree は別名を解いた値の木、list はトークンの並び、order は書かれた順の名前。
type tokenSet struct {
	tree  any
	list  []domain.Token
	order []string
}

// designSystem は、デザインシステムのファイルを読んで契約のスキーマで検証し、テンプレートのファイルと tokens を読んで返す。
func (u Render) designSystem(ctx context.Context, p domain.Path) (designSystem, error) {
	document, err := u.Documents.Read(ctx, p)
	if err != nil {
		return designSystem{}, err
	}
	value, err := domain.ParseJSON(document.Content)
	if err != nil {
		return designSystem{}, at(p, err)
	}
	violations, err := u.Validator.Check(ctx, u.DesignSystemID, document.Content)
	if err != nil {
		return designSystem{}, at(p, err)
	}
	if err := domain.FailuresOf(domain.SchemaViolation, p.String(), violations); err != nil {
		return designSystem{}, err
	}
	object, _ := value.(map[string]any) // 形は design-system.schema.json が決めている
	items, _ := object["templates"].(map[string]any)
	templates := map[string]domain.Template{}
	for name, item := range items {
		relative, _ := item.(string) // 形は design-system.schema.json が決めている
		template, err := u.template(ctx, p, relative)
		if err != nil {
			return designSystem{}, err
		}
		templates[name] = template
	}
	set, _, err := u.checkedTokens(ctx, p, object)
	if err != nil {
		return designSystem{}, err
	}
	return designSystem{templates: templates, tokens: set.tree}, nil
}

// checkedTokens は、デザインシステムの tokens のファイルを読んで検証し、color.light と color.dark の名前のそろいと、
// contrast の文字と地の組の比（WCAG 2.2 の 1.4.3 の 4.5:1）を確かめる。比は組ごとの結果を返す。
func (u Render) checkedTokens(ctx context.Context, p domain.Path, object map[string]any) (tokenSet, []domain.ContrastResult, error) {
	relative, _ := object["tokens"].(string) // 形は design-system.schema.json が決めている
	set, err := u.tokens(ctx, p, relative)
	if err != nil {
		return tokenSet{}, nil, err
	}
	tokensPath := path.Join(path.Dir(p.String()), relative)
	if err := domain.CheckLightDark(set.tree, tokensPath); err != nil {
		return tokenSet{}, nil, err
	}
	results, err := domain.CheckContrast(set.tree, domain.ContrastPairs(object), p.String())
	if err != nil {
		return tokenSet{}, nil, err
	}
	return set, results, nil
}

// tokens は、デザイントークンのファイル（デザインシステムのファイルのあるディレクトリからの相対の path）を読み、
// design-tokens.schema.json で検証して、JSON Schema で書けない決まり（受け継ぐ型 ・ 別名）を確かめ、別名を解いた値の木を返す。
// グループから型を受け継いだトークンの値は、そのトークンだけを持つ最小のファイルにして同じスキーマで検証する。
func (u Render) tokens(ctx context.Context, designSystem domain.Path, relative string) (tokenSet, error) {
	p, err := domain.NewPath(path.Join(path.Dir(designSystem.String()), relative))
	if err != nil {
		return tokenSet{}, at(designSystem, err)
	}
	document, err := u.Documents.Read(ctx, p)
	if err != nil {
		return tokenSet{}, err
	}
	tokens, err := domain.ParseJSON(document.Content)
	if err != nil {
		return tokenSet{}, at(p, err)
	}
	// どの契約かは、デザインシステムの tokens の欄が決める。ファイルに $schema が無ければ、検証の前に補う
	content := document.Content
	if object, ok := tokens.(map[string]any); ok {
		if _, has := object["$schema"]; !has {
			object["$schema"] = u.DesignTokensID
			if content, err = json.Marshal(object); err != nil {
				return tokenSet{}, err
			}
			delete(object, "$schema")
		}
	}
	violations, err := u.Validator.Check(ctx, u.DesignTokensID, content)
	if err != nil {
		return tokenSet{}, at(p, err)
	}
	if err := domain.FailuresOf(domain.SchemaViolation, p.String(), violations); err != nil {
		return tokenSet{}, err
	}
	resolved, list, err := domain.ResolveTokens(tokens)
	if err != nil {
		return tokenSet{}, inFile(p, err)
	}
	var failures []error
	for _, token := range list {
		if !token.Inherited || token.Alias {
			continue // 自分の $type の値はファイル全体の検証が、別名の値は先のトークンが検証する
		}
		content, err := json.Marshal(map[string]any{
			"$schema": u.DesignTokensID,
			"token":   map[string]any{"$type": token.Type, "$value": token.Value},
		})
		if err != nil {
			return tokenSet{}, err
		}
		violations, err := u.Validator.Check(ctx, u.DesignTokensID, content)
		if err != nil {
			return tokenSet{}, at(p, err)
		}
		for _, v := range violations {
			failures = append(failures, &domain.Failure{
				Code: domain.SchemaViolation, Path: p.String(),
				InstanceLocation:        token.Location.String() + strings.TrimPrefix(v.InstanceLocation.String(), "/token"),
				AbsoluteKeywordLocation: v.AbsoluteKeywordLocation, Message: v.Message,
			})
		}
	}
	if err := errors.Join(failures...); err != nil {
		return tokenSet{}, err
	}
	return tokenSet{tree: resolved, list: list, order: domain.TokenOrder(document.Content)}, nil
}

// inFile は、デザイントークンの中の位置の Failure に、デザイントークンのファイルの path を入れる。
func inFile(p domain.Path, err error) error {
	for _, e := range unjoin(err) {
		var f *domain.Failure
		if errors.As(e, &f) {
			f.Path = p.String()
		}
	}
	return err
}

// unjoin は、errors.Join で束ねた error を 1 つずつに分ける。束ねていなければ、その error 1 つを返す。
func unjoin(err error) []error {
	if joined, ok := err.(interface{ Unwrap() []error }); ok {
		return joined.Unwrap()
	}
	return []error{err}
}

// template は、デザインシステムのファイルのあるディレクトリからの相対の path で、テンプレートのファイルを読む。
// working tree の外を指せば path_outside、読めなければ file_not_found を返す。
func (u Render) template(ctx context.Context, designSystem domain.Path, relative string) (domain.Template, error) {
	p, err := domain.NewPath(path.Join(path.Dir(designSystem.String()), relative))
	if err != nil {
		return domain.Template{}, at(designSystem, err)
	}
	document, err := u.Documents.Read(ctx, p)
	if err != nil {
		return domain.Template{}, err
	}
	return domain.Template{Path: p, Text: string(document.Content)}, nil
}

// page は、インスタンスを読み、Concrete で検証し、x-view でテンプレートを選んで、書き出す HTML 1つを返す。
// 書き出す path は、--out の下に、元の path の .json を .html にしたもの。
func (u Render) page(ctx context.Context, p domain.Path, out domain.Path, ds designSystem) (domain.Page, error) {
	document, err := u.Documents.Read(ctx, p)
	if err != nil {
		return domain.Page{}, err
	}
	value, err := domain.ParseJSON(document.Content)
	if err != nil {
		return domain.Page{}, at(p, err)
	}
	schemaID, ok := domain.SchemaIDOf(value)
	if !ok {
		return domain.Page{}, &domain.Failure{
			Code: domain.SchemaNotFound, Path: p.String(), InstanceLocation: "/$schema",
			Message: "$schema に従う Concrete の $id が無い",
		}
	}
	concrete, err := u.Schemas.Lookup(ctx, schemaID)
	if err != nil {
		return domain.Page{}, at(p, err)
	}
	if schemaID != u.AbstractID {
		violations, err := u.Validator.Check(ctx, u.AbstractID, concrete.Content())
		if err != nil {
			return domain.Page{}, at(p, err)
		}
		var concretePath string
		if concrete.Path() != nil {
			concretePath = concrete.Path().String()
		}
		if err := domain.FailuresOf(domain.SchemaViolation, concretePath, violations); err != nil {
			return domain.Page{}, err
		}
	}
	violations, err := u.Validator.Check(ctx, schemaID, document.Content)
	if err != nil {
		return domain.Page{}, at(p, err)
	}
	if err := domain.FailuresOf(domain.SchemaViolation, p.String(), violations); err != nil {
		return domain.Page{}, err
	}
	template, catalog, err := u.view(ctx, p, concrete, value, ds)
	if err != nil {
		return domain.Page{}, err
	}
	// 描く前に、テンプレートと JS が読む欄を、Concrete とデザイントークンに静的に照らす。
	// カタログの .Value はインスタンスでなくカタログの値なので、.Tokens の欄だけを照らす
	references, err := u.Renderer.References(template)
	if err != nil {
		return domain.Page{}, err
	}
	if catalog != nil {
		references = slices.DeleteFunc(references, func(r domain.Reference) bool { return r.Root != "Tokens" })
	}
	if err := domain.CheckReferences(template, concrete, ds.tokens, references); err != nil {
		return domain.Page{}, err
	}
	if catalog != nil {
		value = catalog
	}
	target, err := domain.NewPath(path.Join(out.String(), strings.TrimSuffix(p.String(), ".json")+".html"))
	if err != nil {
		return domain.Page{}, at(p, err)
	}
	return domain.Page{Out: target, Template: template, Value: value, Tokens: ds.tokens}, nil
}

// view は、描くテンプレートを返す。インスタンスがデザインシステム（x-view が design-system）なら、Semantic Agent Schema が
// 持つカタログのテンプレートと、カタログの値を返す。それ以外は x-view で、使う側のテンプレートを選ぶ。
func (u Render) view(ctx context.Context, p domain.Path, concrete domain.Concrete, value any, ds designSystem) (domain.Template, map[string]any, error) {
	if concrete.ID() != u.DesignSystemID || concrete.View() != "design-system" {
		template, err := domain.SelectTemplate(p, concrete, ds.templates)
		return template, nil, err
	}
	object, _ := value.(map[string]any) // 形は design-system.schema.json が決めている
	set, results, err := u.checkedTokens(ctx, p, object)
	if err != nil {
		return domain.Template{}, nil, err
	}
	catalog, err := domain.Catalog(object, concrete.Content(), set.list, set.order, results)
	if err != nil {
		return domain.Template{}, nil, err
	}
	embedded, err := domain.NewPath("semantic-agent-schema/catalog.html")
	if err != nil {
		return domain.Template{}, nil, err
	}
	return domain.Template{Path: embedded, Text: u.CatalogTemplate}, catalog, nil
}

// overlaps は、書き出す先が入力と重なれば out_overlap を返す。重なるのは、書き出す path が範囲の path か
// デザインシステムの path と同じとき、または --out が範囲の path かデザインシステムの path と同じとき。
func overlaps(in RenderInput, rendered []Rendered) error {
	inputs := map[string]bool{in.DesignSystem.String(): true}
	for _, p := range in.Paths {
		inputs[p.String()] = true
	}
	if inputs[in.Out.String()] {
		return domain.Fail(domain.OutOverlap, in.Out.String(), "--out "+in.Out.String()+" が入力と同じ path")
	}
	for _, r := range rendered {
		if inputs[r.Out.String()] {
			return domain.Fail(domain.OutOverlap, r.Out.String(), r.Out.String()+" は入力の path")
		}
	}
	return nil
}

// at は、path の無い Failure に、その path を入れる。
func at(p domain.Path, err error) error {
	var f *domain.Failure
	if errors.As(err, &f) && f.Path == "" {
		f.Path = p.String()
	}
	return err
}
