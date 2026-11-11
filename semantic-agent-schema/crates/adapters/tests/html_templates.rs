//! 描画のテンプレートの処理（minijinja）の試験。テンプレートを静的に読む（欄 ・ 渡していない名前 ・
//! `<script>` と `<style>` への差し込み ・ JS の構文）ことと、描く（エスケープ ・ 無い欄 ・ 失敗）ことを確かめる。
//! 試験の本体には、ループと if を書かない。確認は関数にして、問題の一覧を返す。

use semantic_agent_schema_adapters::outbound::html_templates::HtmlTemplates;
use semantic_agent_schema_application::ports::PageTemplates;
use semantic_agent_schema_application::{TemplateAnalysis, TemplateSource};
use semantic_agent_schema_domain::{ErrorCode, Failure, Path};
use serde_json::{Value, json};

fn source(text: &str) -> TemplateSource {
    TemplateSource {
        path: Path::new("design/templates/t.html").unwrap(),
        text: text.to_owned(),
    }
}

fn analyze(text: &str) -> Result<TemplateAnalysis, Failure> {
    HtmlTemplates.analyze(&source(text))
}

/// 読む欄を `value.a[].b@行` の形で返す。
fn references(text: &str) -> Vec<String> {
    analyze(text)
        .unwrap()
        .references
        .iter()
        .map(|reference| format!("{reference}@{}", reference.line))
        .collect()
}

fn unknown_names(text: &str) -> Vec<(String, u32)> {
    analyze(text).unwrap().unknown_names
}

/// 値を差し込んだ所を `要素@行` の形で返す。
fn injections(text: &str) -> Vec<String> {
    analyze(text)
        .unwrap()
        .injections
        .iter()
        .map(|injection| format!("{}@{}", injection.element, injection.line))
        .collect()
}

fn failure_of(text: &str) -> (ErrorCode, Option<u32>) {
    let failure = analyze(text).unwrap_err();
    (failure.code(), failure.line())
}

fn rendered(text: &str, value: &Value, tokens: &Value) -> Result<String, Failure> {
    HtmlTemplates.render(&source(text), value, tokens, &json!([]))
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

// ---- 欄の参照 ----

#[test]
fn 属性の参照は_連なった名前の1つの欄として集まる() {
    assert_eq!(
        references("<h1>{{ value.title }}</h1>\n{{ tokens.space.small.value }}"),
        strings(&["value.title@1", "tokens.space.small.value@2"])
    );
}

#[test]
fn for_の変数は_配列の要素の欄になる() {
    let text = "{% for d in value.decisions %}\n{{ d.text }}\n{% endfor %}";
    assert_eq!(
        references(text),
        strings(&["value.decisions@1", "value.decisions[].text@2"])
    );
}

#[test]
fn set_と_with_に入れた欄も_たどる() {
    let text = "{% set d = value.decisions %}{{ d[0].text }}{% with t = tokens.space %}{{ t.small }}{% endwith %}";
    assert_eq!(
        references(text),
        strings(&[
            "value.decisions@1",
            "value.decisions[].text@1",
            "tokens.space@1",
            "tokens.space.small@1"
        ])
    );
}

#[test]
fn 添字の文字列は_欄の名前になる() {
    assert_eq!(
        references("{{ value['title'] }}"),
        strings(&["value.title@1"])
    );
}

#[test]
fn tojson_は値をそのまま渡すので_その先の欄を読んだことになる() {
    assert_eq!(
        references("{% set s = value.decisions | tojson %}{{ s }}"),
        strings(&["value.decisions@1"])
    );
}

#[test]
fn メソッドの呼び出しの名前は_欄として読まない() {
    assert_eq!(
        references("{{ value.title.upper() }}"),
        strings(&["value.title@1"])
    );
}

#[test]
fn 作った名前の下は_for_の外では使えない() {
    let text = "{% for d in value.decisions %}{% endfor %}{{ d }}";
    assert_eq!(unknown_names(text), vec![("d".to_owned(), 1)]);
}

#[test]
fn value_と_tokens_のほかの名前は_渡していない名前になる() {
    assert_eq!(
        unknown_names("{{ value.title }}\n{{ title }}"),
        vec![("title".to_owned(), 2)]
    );
}

#[test]
fn 関数と_loop_と_マクロの引数は_渡していない名前にならない() {
    let text = "{% macro m(a) %}{{ a }}{% endmacro %}{% for i in range(3) %}{{ loop.index }}{{ m(i) }}{% endfor %}";
    assert_eq!(unknown_names(text), Vec::<(String, u32)>::new());
}

// ---- script と style への差し込み ----

#[test]
fn script_の中への差し込みは_値でも_tojson_でも_差し込みになる() {
    let text = "<p></p>\n<script>\nconst a = {{ value | tojson }};\nconst b = {{ tokens.space.small.value }};\n</script>";
    assert_eq!(injections(text), strings(&["script@3", "script@4"]));
}

#[test]
fn type_が_json_の_script_には_tojson_を差し込める() {
    let text = "<script type=\"application/json\" id=\"d\">{{ value | tojson }}</script>";
    assert_eq!(injections(text), Vec::<String>::new());
}

#[test]
fn style_の中への_value_の差し込みは_差し込みになる() {
    let text = "<style>\nh1::after { content: \"{{ value.title }}\"; }\n</style>";
    assert_eq!(injections(text), strings(&["style@2"]));
}

#[test]
fn style_の中の_tokens_は_差し込める() {
    let text = "<style>h1 { padding: {{ tokens.space.small.css }}; }</style>";
    assert_eq!(injections(text), Vec::<String>::new());
}

#[test]
fn style_の中への差し込みは_変数に入れた_value_でも_見つける() {
    let text = "{% set t = value.title %}<style>\n{{ t }}\n</style>";
    assert_eq!(injections(text), strings(&["style@2"]));
}

#[test]
fn style_の中への差し込みは_for_の変数でも_見つける() {
    let text = "<style>{% for d in value.decisions %}\n{{ d.text }}\n{% endfor %}</style>";
    assert_eq!(injections(text), strings(&["style@2"]));
}

#[test]
fn script_と_style_の外への差し込みは_差し込みにならない() {
    let text =
        "<p data-x=\"{{ value.title }}\">{{ value.title }}</p><style></style><script></script>";
    assert_eq!(injections(text), Vec::<String>::new());
}

#[test]
fn 大文字の_script_要素も_差し込みを見つける() {
    assert_eq!(
        injections("<SCRIPT>{{ value.title }}</SCRIPT>"),
        strings(&["script@1"])
    );
}

// ---- JS ----

const DATA: &str = "<script type=\"application/json\" id=\"doc\">{{ value | tojson }}</script>\n";

fn with_js(js: &str) -> String {
    format!("{DATA}<script>\n{js}\n</script>\n")
}

#[test]
fn js_が_json_parse_で読んだデータの欄を_行つきで集める() {
    let text = with_js(
        "const doc = JSON.parse(document.getElementById(\"doc\").textContent);\nfor (const d of doc.decisions) { console.log(d.text, d.owner, doc.decisions.length); }",
    );
    assert_eq!(
        references(&text),
        strings(&[
            "value.decisions@4",
            "value.decisions[].text@4",
            "value.decisions[].owner@4",
            "value.decisions.length@4",
            "value.decisions@4",
        ])
    );
}

#[test]
fn js_の添字は_配列の要素の欄になる() {
    let text = with_js(
        "const doc = JSON.parse(document.getElementById(\"doc\").textContent);\nconst first = doc.decisions[0];\nconsole.log(first.text);",
    );
    assert_eq!(
        references(&text),
        strings(&[
            "value.decisions[]@4",
            "value.decisions@4",
            "value.decisions[].text@5"
        ])
    );
}

#[test]
fn js_のメソッドの呼び出しの名前は_欄として読まない() {
    let text = with_js(
        "const doc = JSON.parse(document.getElementById(\"doc\").textContent);\ndoc.decisions.map((d) => d);",
    );
    assert_eq!(references(&text), strings(&["value.decisions@4"]));
}

#[test]
fn js_がデータの無い_id_を読んでも_欄は集まらない() {
    let text = with_js(
        "const doc = JSON.parse(document.getElementById(\"other\").textContent);\nconsole.log(doc.anything);",
    );
    assert_eq!(references(&text), Vec::<String>::new());
}

#[test]
fn js_の構文の誤りは_template_invalid_で_誤りの行を持つ() {
    let text = with_js("const a = 1;\nfor (const d of [1] { console.log(d); }");
    assert_eq!(failure_of(&text), (ErrorCode::TemplateInvalid, Some(4)));
}

#[test]
fn テンプレートの記法の誤りは_template_invalid_で_誤りの行を持つ() {
    assert_eq!(
        failure_of("<p>ok</p>\n<p>{{ value.title</p>"),
        (ErrorCode::TemplateInvalid, Some(2))
    );
}

#[test]
fn type_が_module_の_script_は_モジュールとして読む() {
    let text =
        "<script type=\"module\">\nimport { a } from \"./a.js\";\nconsole.log(a);\n</script>";
    assert_eq!(references(text), Vec::<String>::new());
}

#[test]
fn classic_script_の_import_文は_構文の誤りになる() {
    let text = "<script>\nimport { a } from \"./a.js\";\n</script>";
    assert_eq!(failure_of(text).0, ErrorCode::TemplateInvalid);
}

// ---- 描く ----

#[test]
fn 値は_html_としてエスケープして描く() {
    let html = rendered(
        "<p>{{ value.title }}</p>",
        &json!({"title": "<b>\"x\" & 'y'</b>"}),
        &json!({}),
    );
    assert_eq!(
        html.unwrap(),
        "<p>&lt;b&gt;&quot;x&quot; &amp; &#x27;y&#x27;&lt;&#x2f;b&gt;</p>"
    );
}

#[test]
fn エスケープは_ファイルの拡張子に依らず掛かる() {
    let template = TemplateSource {
        path: Path::new("design/templates/t.tmpl").unwrap(),
        text: "{{ value.title }}".to_owned(),
    };
    let html = HtmlTemplates.render(&template, &json!({"title": "<i>"}), &json!({}), &json!([]));
    assert_eq!(html.unwrap(), "&lt;i&gt;");
}

#[test]
fn tojson_は_script_を閉じる文字列を_そのまま出さない() {
    let html = rendered(
        "<script type=\"application/json\">{{ value | tojson }}</script>",
        &json!({"title": "</script><script>alert(1)</script>"}),
        &json!({}),
    )
    .unwrap();
    assert_eq!(html.matches("</script>").count(), 1);
}

#[test]
fn 値が無い任意の欄は_空で描く() {
    let html = rendered(
        "<p>[{{ value.status }}]</p>",
        &json!({"title": "x"}),
        &json!({}),
    );
    assert_eq!(html.unwrap(), "<p>[]</p>");
}

#[test]
fn 描く途中の失敗は_template_invalid_で_行を持つ() {
    let failure = rendered(
        "<p></p>\n{{ value.title | nosuchfilter }}",
        &json!({}),
        &json!({}),
    )
    .unwrap_err();
    assert_eq!(
        (failure.code(), failure.line()),
        (ErrorCode::TemplateInvalid, Some(2))
    );
}

#[test]
fn 末尾の改行は残す() {
    let html = rendered("<p></p>\n", &json!({}), &json!({}));
    assert_eq!(html.unwrap(), "<p></p>\n");
}

#[test]
fn カタログは_名前と_色の行を描く() {
    let catalog = json!({
        "name": "試験用", "definition": "定義", "notation": "minijinja 3.0.5", "tokensFile": "t.tokens.json",
        "templateCount": 1,
        "colors": [{"name": "ink", "description": "本文", "light": "#000000", "hasLight": true, "dark": "#ffffff", "hasDark": true}],
        "contrast": [], "typography": [], "spaces": [], "templates": [], "fields": [], "rules": [],
    });
    let html = HtmlTemplates.render_catalog(&catalog).unwrap();
    assert_eq!(
        (
            html.contains("<title>試験用</title>"),
            html.contains("background:#000000"),
            html.contains("contrast に組が無い"),
        ),
        (true, true, true)
    );
}

// ---- changes（変わった位置の一覧） ----

#[test]
fn changes_の要素の欄を_欄として読む() {
    assert_eq!(
        references("{% for c in changes %}{{ c.location }}{{ c.op }}{% endfor %}"),
        strings(&["changes[].location@1", "changes[].op@1"])
    );
}

#[test]
fn changes_は_渡す名前なので_渡していない名前に入らない() {
    assert_eq!(
        unknown_names("{% for c in changes %}{{ c.op }}{% endfor %}"),
        Vec::<(String, u32)>::new()
    );
}

#[test]
fn テンプレートは_changes_で変わった位置を引ける() {
    let template = source("{% for c in changes %}[{{ c.location }}:{{ c.op }}]{% endfor %}");
    let html = HtmlTemplates.render(
        &template,
        &json!({}),
        &json!({}),
        &json!([{"location": "/a", "op": "add"}, {"location": "/b", "op": "replace"}]),
    );
    assert_eq!(
        html.map(|text| text.replace("&#x2f;", "/")),
        Ok("[/a:add][/b:replace]".to_owned())
    );
}

#[test]
fn changes_の値を_script_に差し込めば_差し込みとして断る() {
    assert_eq!(
        injections("<script>const x = {{ changes | tojson }};</script>"),
        strings(&["script@1"])
    );
}
