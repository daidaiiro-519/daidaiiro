package domain_test

import (
	"testing"

	"github.com/daidaiiro-519/daidaiiro/semantic-agent-schema/internal/authoring/domain"
)

func resolved(t *testing.T, tokens string) (any, []domain.Token) {
	t.Helper()
	value, err := domain.ParseJSON([]byte(tokens))
	if err != nil {
		t.Fatalf("ParseJSON(%s) = %v", tokens, err)
	}
	tree, list, err := domain.ResolveTokens(value)
	if err != nil {
		t.Fatalf("ResolveTokens(%s) = %v", tokens, err)
	}
	return tree, list
}

func colors(lightBg, lightInk, darkBg, darkInk string) string {
	c := func(hex string) string {
		return `{"$value": {"colorSpace": "srgb", "components": [` + hex + `]}}`
	}
	return `{"color": {"$type": "color", "light": {"bg": ` + c(lightBg) + `, "ink": ` + c(lightInk) + `}, "dark": {"bg": ` + c(darkBg) + `, "ink": ` + c(darkInk) + `}}}`
}

// 同値分割：比（黒と白 21:1 ・ 同じ色 1:1 ・ 4.5 の境界の上と下）× 明暗（両方 ・ 暗だけ）。
func TestCheckContrast(t *testing.T) {
	t.Parallel()
	pair := []domain.ContrastPair{{Text: "ink", Background: "bg", Use: "本文"}}
	cases := []struct {
		name      string
		tokens    string
		pairs     []domain.ContrastPair
		wantCode  string
		wantLight string
		wantDark  string
	}{
		{name: "黒と白は 21:1 で通る", tokens: colors("1, 1, 1", "0, 0, 0", "0, 0, 0", "1, 1, 1"), pairs: pair, wantLight: "21.0", wantDark: "21.0"},
		{name: "同じ色は 1:1 で明暗とも違反", tokens: colors("1, 1, 1", "1, 1, 1", "0, 0, 0", "0, 0, 0"), pairs: pair, wantCode: "contrast_insufficient", wantLight: "1.0", wantDark: "1.0"},
		{name: "4.5:1 をわずかに下回る灰（#777777 は 4.48:1）は違反", tokens: colors("1, 1, 1", "0.4667, 0.4667, 0.4667", "0, 0, 0", "1, 1, 1"), pairs: pair, wantCode: "contrast_insufficient", wantLight: "4.4", wantDark: "21.0"},
		{name: "4.5:1 をわずかに上回る灰（#767676 は 4.54:1）は通る", tokens: colors("1, 1, 1", "0.4627, 0.4627, 0.4627", "0, 0, 0", "1, 1, 1"), pairs: pair, wantLight: "4.5", wantDark: "21.0"},
		{name: "暗だけが違反でも違反", tokens: colors("1, 1, 1", "0, 0, 0", "0, 0, 0", "0.2, 0.2, 0.2"), pairs: pair, wantCode: "contrast_insufficient", wantLight: "21.0", wantDark: "1.6"},
		{name: "組の名前が無ければ schema_violation", tokens: colors("1, 1, 1", "0, 0, 0", "0, 0, 0", "1, 1, 1"), pairs: []domain.ContrastPair{{Text: "nothing", Background: "bg"}}, wantCode: "schema_violation"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			t.Parallel()
			tree, _ := resolved(t, c.tokens)
			results, err := domain.CheckContrast(tree, c.pairs, "design/system.json")
			if got := codeOf(err); got != c.wantCode {
				t.Fatalf("CheckContrast(%s) = %v, want code %q", c.name, err, c.wantCode)
			}
			if c.wantLight == "" || len(results) != 1 {
				return
			}
			if got := domain.FormatRatio(results[0].Light.Ratio); got != c.wantLight {
				t.Errorf("CheckContrast(%s) light = %s, want %s", c.name, got, c.wantLight)
			}
			if got := domain.FormatRatio(results[0].Dark.Ratio); got != c.wantDark {
				t.Errorf("CheckContrast(%s) dark = %s, want %s", c.name, got, c.wantDark)
			}
		})
	}
}

func TestCheckLightDark(t *testing.T) {
	t.Parallel()
	c := `{"$value": {"colorSpace": "srgb", "components": [0, 0, 0]}}`
	cases := []struct {
		name     string
		tokens   string
		wantCode string
	}{
		{name: "名前が同じ", tokens: `{"color": {"$type": "color", "light": {"bg": ` + c + `}, "dark": {"bg": ` + c + `}}}`},
		{name: "dark に足りない", tokens: `{"color": {"$type": "color", "light": {"bg": ` + c + `, "ink": ` + c + `}, "dark": {"bg": ` + c + `}}}`, wantCode: "light_dark_mismatch"},
		{name: "light に足りない", tokens: `{"color": {"$type": "color", "light": {"bg": ` + c + `}, "dark": {"bg": ` + c + `, "ink": ` + c + `}}}`, wantCode: "light_dark_mismatch"},
		{name: "light だけなら切り替えが無いので通す", tokens: `{"color": {"$type": "color", "light": {"bg": ` + c + `}}}`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			tree, _ := resolved(t, tc.tokens)
			if got := codeOf(domain.CheckLightDark(tree, "t.tokens.json")); got != tc.wantCode {
				t.Errorf("CheckLightDark(%s) code = %q, want %q", tc.name, got, tc.wantCode)
			}
		})
	}
}

func TestCatalogHasSectionsFromInstanceSchemaAndTokens(t *testing.T) {
	t.Parallel()
	tokens := colors("1, 1, 1", "0, 0, 0", "0, 0, 0", "1, 1, 1")
	tree, list := resolved(t, tokens)
	pairs := []domain.ContrastPair{{Text: "ink", Background: "bg", Use: "本文"}}
	results, err := domain.CheckContrast(tree, pairs, "d.json")
	if err != nil {
		t.Fatalf("CheckContrast = %v", err)
	}
	object := map[string]any{"name": "試験", "templates": map[string]any{"memo": "t/memo.html"}, "tokens": "a.tokens.json",
		"templateLanguage": map[string]any{"name": "html/template", "version": "go1.27"}}
	schema := `{"x-prompt": {"meaning": "定義", "when": "いつ", "rules": [{"id": "r1", "rule": "規則", "check": "確かめ", "why": "なぜ", "good": [{"value": "良"}], "bad": [{"value": "悪"}]}]},
		"properties": {"name": {"x-prompt": {"meaning": "名前", "when": "w", "rules": []}}}}`
	catalog, err := domain.Catalog(object, []byte(schema), list, domain.TokenOrder([]byte(tokens)), results)
	if err != nil {
		t.Fatalf("Catalog = %v", err)
	}
	if catalog["name"] != "試験" || catalog["definition"] != "定義" || catalog["templateCount"] != 1 {
		t.Errorf("Catalog name, definition, templateCount = %v, %v, %v", catalog["name"], catalog["definition"], catalog["templateCount"])
	}
	if got := len(catalog["colors"].([]any)); got != 2 {
		t.Errorf("Catalog colors = %d, want 2（bg ・ ink。明と暗は同じ行）", got)
	}
	if got := len(catalog["rules"].([]any)); got != 1 {
		t.Errorf("Catalog rules = %d, want 1", got)
	}
	if got := len(catalog["fields"].([]any)); got != 2 {
		t.Errorf("Catalog fields = %d, want 2（全体と name）", got)
	}
	first := catalog["contrast"].([]any)[0].(map[string]any)
	if first["light"].(map[string]any)["ratio"] != "21.0" {
		t.Errorf("Catalog contrast light ratio = %v, want 21.0", first["light"])
	}
}
