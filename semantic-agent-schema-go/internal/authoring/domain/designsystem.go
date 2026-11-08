package domain

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"slices"
	"strconv"
	"strings"
)

// MinContrast は、文字と地の比の下限。WCAG 2.2 の達成基準 1.4.3（通常の文字）の 4.5:1。
const MinContrast = 4.5

// ContrastPair は、デザインシステムの contrast の1組。文字の色と地の色を、color.light ・ color.dark の下のトークンの名前で持つ。
type ContrastPair struct {
	Text, Background, Use string
}

// ContrastMode は、1つの組の、明か暗での比と合否。
type ContrastMode struct {
	Ratio                  float64
	Pass                   bool
	TextCSS, BackgroundCSS string
}

// ContrastResult は、1つの組の、明と暗の結果。
type ContrastResult struct {
	Pair        ContrastPair
	Light, Dark ContrastMode
}

// ContrastPairs は、デザインシステムの contrast を読む。無ければ空。形は design-system.schema.json が決めている。
func ContrastPairs(designSystem map[string]any) []ContrastPair {
	items, _ := designSystem["contrast"].([]any)
	pairs := make([]ContrastPair, 0, len(items))
	for _, item := range items {
		object, _ := item.(map[string]any)
		text, _ := object["text"].(string)
		background, _ := object["background"].(string)
		use, _ := object["use"].(string)
		pairs = append(pairs, ContrastPair{Text: text, Background: background, Use: use})
	}
	return pairs
}

// CheckLightDark は、ドメインサービス「レンダラー」の機械的な検証。color.light と color.dark の両方が在るとき、
// トークンの名前が過不足なく同じかを確かめる。違えば light_dark_mismatch を返す。片方しか無ければ、明暗の切り替えが無いので通す。
// tokens は、別名を解いた値の木。tokensPath は、違反に入れるデザイントークンのファイルの path。
func CheckLightDark(tokens any, tokensPath string) error {
	light, okLight := group(tokens, "color", "light")
	dark, okDark := group(tokens, "color", "dark")
	if !okLight || !okDark {
		return nil
	}
	lightNames, darkNames := leafNames(light), leafNames(dark)
	var onlyLight, onlyDark []string
	for _, n := range lightNames {
		if !slices.Contains(darkNames, n) {
			onlyLight = append(onlyLight, n)
		}
	}
	for _, n := range darkNames {
		if !slices.Contains(lightNames, n) {
			onlyDark = append(onlyDark, n)
		}
	}
	if len(onlyLight) == 0 && len(onlyDark) == 0 {
		return nil
	}
	var parts []string
	if len(onlyLight) > 0 {
		parts = append(parts, "color.dark に無い名前："+strings.Join(onlyLight, " ・ "))
	}
	if len(onlyDark) > 0 {
		parts = append(parts, "color.light に無い名前："+strings.Join(onlyDark, " ・ "))
	}
	return &Failure{Code: LightDarkMismatch, Path: tokensPath, InstanceLocation: "/color", Message: strings.Join(parts, "。")}
}

// CheckContrast は、ドメインサービス「レンダラー」の機械的な検証。contrast の組ごとに、明と暗の両方で文字と地の比を
// WCAG の relative luminance の式で計算し、4.5:1 に満たなければ contrast_insufficient を返す。組の名前が
// color.light か color.dark に無いか、比を計算できない色は schema_violation を返す。結果は、違反があっても組の並びで返す。
// path は、違反に入れるデザインシステムのファイルの path。
func CheckContrast(tokens any, pairs []ContrastPair, path string) ([]ContrastResult, error) {
	var failures []error
	results := make([]ContrastResult, 0, len(pairs))
	for i, pair := range pairs {
		at := "/contrast/" + strconv.Itoa(i)
		result := ContrastResult{Pair: pair}
		for _, mode := range []string{"light", "dark"} {
			m, err := contrastIn(tokens, mode, pair)
			if err != nil {
				failures = append(failures, &Failure{Code: SchemaViolation, Path: path, InstanceLocation: at, Message: err.Error()})
				continue
			}
			if !m.Pass {
				failures = append(failures, &Failure{
					Code: ContrastInsufficient, Path: path, InstanceLocation: at,
					Message: fmt.Sprintf("%s と %s の比が %s で %s:1（4.5:1 未満）", pair.Text, pair.Background, mode, FormatRatio(m.Ratio)),
				})
			}
			if mode == "light" {
				result.Light = m
			} else {
				result.Dark = m
			}
		}
		results = append(results, result)
	}
	return results, errors.Join(failures...)
}

// FormatRatio は、比を小数第1位で表す。切り捨てるので、4.5 に満たない比が 4.5 に見えない。
func FormatRatio(ratio float64) string {
	return strconv.FormatFloat(math.Floor(ratio*10)/10, 'f', 1, 64)
}

func contrastIn(tokens any, mode string, pair ContrastPair) (ContrastMode, error) {
	text, err := colorOf(tokens, mode, pair.Text)
	if err != nil {
		return ContrastMode{}, err
	}
	background, err := colorOf(tokens, mode, pair.Background)
	if err != nil {
		return ContrastMode{}, err
	}
	if background.alpha < 1 {
		return ContrastMode{}, errors.New(pair.Background + " は透明を含む色で、地として比を計算できない")
	}
	// 文字の透明は、地の上に重ねた色で比べる
	blended := rgb{
		r:     text.r*text.alpha + background.r*(1-text.alpha),
		g:     text.g*text.alpha + background.g*(1-text.alpha),
		b:     text.b*text.alpha + background.b*(1-text.alpha),
		alpha: 1,
	}
	ratio := contrastRatio(luminance(blended), luminance(background))
	return ContrastMode{Ratio: ratio, Pass: ratio >= MinContrast, TextCSS: text.css, BackgroundCSS: background.css}, nil
}

// contrastRatio は、WCAG 2.2 の contrast ratio。(明るい方の L + 0.05) / (暗い方の L + 0.05)。
func contrastRatio(a, b float64) float64 {
	if a < b {
		a, b = b, a
	}
	return (a + 0.05) / (b + 0.05)
}

// luminance は、WCAG 2.2 の relative luminance。sRGB の成分を線形にして 0.2126 R + 0.7152 G + 0.0722 B。
func luminance(c rgb) float64 {
	return 0.2126*linear(c.r) + 0.7152*linear(c.g) + 0.0722*linear(c.b)
}

func linear(v float64) float64 {
	if v <= 0.04045 {
		return v / 12.92
	}
	return math.Pow((v+0.055)/1.055, 2.4)
}

// rgb は、sRGB の成分（0〜1）と alpha。css は、テンプレートに渡す CSS の文字列。
type rgb struct {
	r, g, b, alpha float64
	css            string
}

// colorOf は、color.<mode> の下の名前の色を sRGB で返す。比を計算できる色空間は srgb だけ。
func colorOf(tokens any, mode, name string) (rgb, error) {
	node := tokens
	for _, step := range append([]string{"color", mode}, strings.Split(name, ".")...) {
		object, ok := node.(map[string]any)
		if !ok {
			return rgb{}, errors.New(name + " は color." + mode + " に無い")
		}
		node, ok = object[step]
		if !ok {
			return rgb{}, errors.New(name + " は color." + mode + " に無い")
		}
	}
	object, ok := node.(map[string]any)
	if !ok || object["colorSpace"] == nil {
		return rgb{}, errors.New("color." + mode + "." + name + " は色のトークンでない")
	}
	if space, _ := object["colorSpace"].(string); space != "srgb" {
		return rgb{}, errors.New("color." + mode + "." + name + " の色空間 " + space + " は、比を計算できない（srgb だけ）")
	}
	components, _ := object["components"].([]any)
	values := [3]float64{}
	for i := 0; i < 3 && i < len(components); i++ {
		values[i], _ = number(components[i]) // none（文字列）は 0
	}
	alpha := 1.0
	if a, ok := number(object["alpha"]); ok {
		alpha = a
	}
	css, _ := object["css"].(string)
	return rgb{r: values[0], g: values[1], b: values[2], alpha: alpha, css: css}, nil
}

// group は、木の中の名前の並びのグループを返す。
func group(tree any, names ...string) (map[string]any, bool) {
	node := tree
	for _, n := range names {
		object, ok := node.(map[string]any)
		if !ok {
			return nil, false
		}
		node, ok = object[n]
		if !ok {
			return nil, false
		}
	}
	object, ok := node.(map[string]any)
	return object, ok
}

// leafNames は、グループの下のトークンの名前（a.b の形）を、名前の順で返す。トークンは css を持つオブジェクト。
func leafNames(node map[string]any) []string {
	var names []string
	var walk func(object map[string]any, prefix string)
	walk = func(object map[string]any, prefix string) {
		for key, child := range object {
			c, ok := child.(map[string]any)
			if !ok {
				continue
			}
			name := prefix + key
			if _, isToken := c["css"]; isToken {
				names = append(names, name)
				continue
			}
			walk(c, name+".")
		}
	}
	walk(node, "")
	slices.Sort(names)
	return names
}

// OrderedKeys は、JSON のオブジェクトのキーを、書かれた順で返す。オブジェクトでなければ空。
func OrderedKeys(raw []byte) []string {
	decoder := json.NewDecoder(bytes.NewReader(raw))
	if t, err := decoder.Token(); err != nil || t != json.Delim('{') {
		return nil
	}
	var keys []string
	for decoder.More() {
		t, err := decoder.Token()
		if err != nil {
			return keys
		}
		key, _ := t.(string)
		keys = append(keys, key)
		var skip json.RawMessage
		if err := decoder.Decode(&skip); err != nil {
			return keys
		}
	}
	return keys
}

// TokenOrder は、デザイントークンのファイルの、トークンの名前（a.b の形）を書かれた順で返す。
func TokenOrder(content []byte) []string {
	var names []string
	var walk func(raw []byte, prefix string)
	walk = func(raw []byte, prefix string) {
		decoder := json.NewDecoder(bytes.NewReader(raw))
		if t, err := decoder.Token(); err != nil || t != json.Delim('{') {
			return
		}
		for decoder.More() {
			t, err := decoder.Token()
			if err != nil {
				return
			}
			key, _ := t.(string)
			var child json.RawMessage
			if err := decoder.Decode(&child); err != nil {
				return
			}
			if strings.HasPrefix(key, "$") && key != "$root" {
				continue
			}
			if slices.Contains(OrderedKeys(child), "$value") {
				names = append(names, prefix+key)
				continue
			}
			walk(child, prefix+key+".")
		}
	}
	walk(content, "")
	return names
}

// Name は、トークンの tokens の中の位置（/color/light/bg）から、名前（color.light.bg）を返す。
func (t Token) Name() string {
	parts := strings.Split(strings.TrimPrefix(t.Location.String(), "/"), "/")
	for i, p := range parts {
		parts[i] = strings.ReplaceAll(strings.ReplaceAll(p, "~1", "/"), "~0", "~")
	}
	return strings.Join(parts, ".")
}

// Catalog は、カタログのテンプレートに .Value として渡す値。デザインシステムのインスタンス ・ 契約のスキーマの x-prompt ・
// 解いたデザイントークン ・ 文字と地の組の結果から作る。
// object はデザインシステムのインスタンス、schema は design-system.schema.json（JSON のバイト列）、
// tokens は ResolveTokens の並びで order は TokenOrder（書かれた順）、results は CheckContrast の結果。
func Catalog(object map[string]any, schema []byte, tokens []Token, order []string, results []ContrastResult) (map[string]any, error) {
	var root map[string]any
	if err := json.Unmarshal(schema, &root); err != nil {
		return nil, err
	}
	rootPrompt, _ := root["x-prompt"].(map[string]any)
	name, _ := object["name"].(string)
	language, _ := object["templateLanguage"].(map[string]any)
	languageName, _ := language["name"].(string)
	languageVersion, _ := language["version"].(string)
	tokensFile, _ := object["tokens"].(string)
	views, _ := object["templates"].(map[string]any)

	sorted := slices.Clone(tokens)
	rank := func(t Token) int {
		if i := slices.Index(order, t.Name()); i >= 0 {
			return i
		}
		return len(order)
	}
	slices.SortStableFunc(sorted, func(a, b Token) int { return rank(a) - rank(b) })

	byName := map[string]Token{}
	for _, t := range sorted {
		byName[t.Name()] = t
	}
	var colors, typography, spaces []any
	seen := map[string]bool{}
	for _, t := range sorted {
		n := t.Name()
		switch {
		case t.Type == "color" && (strings.HasPrefix(n, "color.light.") || strings.HasPrefix(n, "color.dark.")):
			short := strings.TrimPrefix(strings.TrimPrefix(n, "color.light."), "color.dark.")
			if seen[short] {
				continue // 明と暗は同じ名前の行に載せる
			}
			seen[short] = true
			entry := map[string]any{"name": short, "description": t.Description, "light": "", "hasLight": false, "dark": "", "hasDark": false}
			if l, ok := byName["color.light."+short]; ok {
				entry["light"], entry["hasLight"], entry["description"] = CSSOf(l.Type, l.Value), true, l.Description
			}
			if d, ok := byName["color.dark."+short]; ok {
				entry["dark"], entry["hasDark"] = CSSOf(d.Type, d.Value), true
				if entry["description"] == "" {
					entry["description"] = d.Description
				}
			}
			colors = append(colors, entry)
		case t.Type == "dimension":
			spaces = append(spaces, map[string]any{"name": n, "description": t.Description, "css": CSSOf(t.Type, t.Value)})
		case t.Type == "fontFamily" || t.Type == "fontWeight" || t.Type == "number":
			typography = append(typography, map[string]any{
				"name": n, "type": t.Type, "description": t.Description, "css": CSSOf(t.Type, t.Value),
				"family": t.Type == "fontFamily", "weight": t.Type == "fontWeight",
			})
		}
	}

	contrast := make([]any, 0, len(results))
	for _, r := range results {
		mode := func(m ContrastMode) map[string]any {
			return map[string]any{"ratio": FormatRatio(m.Ratio), "pass": m.Pass, "text": m.TextCSS, "background": m.BackgroundCSS}
		}
		contrast = append(contrast, map[string]any{
			"text": r.Pair.Text, "background": r.Pair.Background, "use": r.Pair.Use,
			"light": mode(r.Light), "dark": mode(r.Dark),
		})
	}

	templates := make([]any, 0, len(views))
	for _, view := range sortedNames(views) {
		file, _ := views[view].(string)
		templates = append(templates, map[string]any{"view": view, "file": file})
	}

	fields := []any{}
	rules := []any{}
	collect := func(field string, prompt map[string]any) {
		meaning, _ := prompt["meaning"].(string)
		when, _ := prompt["when"].(string)
		fields = append(fields, map[string]any{"field": field, "meaning": meaning, "when": when})
		items, _ := prompt["rules"].([]any)
		for _, item := range items {
			r, _ := item.(map[string]any)
			rules = append(rules, map[string]any{
				"field": field, "id": r["id"], "rule": r["rule"], "check": r["check"], "why": r["why"],
				"good": examples(r["good"]), "bad": examples(r["bad"]),
			})
		}
	}
	collect("（全体）", rootPrompt)
	properties, _ := root["properties"].(map[string]any)
	var rawProperties struct {
		Properties json.RawMessage `json:"properties"`
	}
	if err := json.Unmarshal(schema, &rawProperties); err != nil {
		return nil, err
	}
	for _, key := range OrderedKeys(rawProperties.Properties) {
		property, _ := properties[key].(map[string]any)
		if prompt, ok := property["x-prompt"].(map[string]any); ok {
			collect(key, prompt)
		}
	}

	meaning, _ := rootPrompt["meaning"].(string)
	return map[string]any{
		"name": name, "definition": meaning,
		"notation": languageName + " " + languageVersion, "tokensFile": tokensFile, "templateCount": len(views),
		"colors": colors, "contrast": contrast, "typography": typography, "spaces": spaces,
		"templates": templates, "fields": fields, "rules": rules,
	}, nil
}

func examples(v any) []any {
	items, _ := v.([]any)
	out := make([]any, 0, len(items))
	for _, item := range items {
		object, _ := item.(map[string]any)
		out = append(out, fmt.Sprint(object["value"]))
	}
	return out
}

// number は、ParseJSON が読んだ数（json.Number）か float64 を float64 にする。数でなければ false。
func number(v any) (float64, bool) {
	switch n := v.(type) {
	case json.Number:
		f, err := n.Float64()
		return f, err == nil
	case float64:
		return n, true
	}
	return 0, false
}
