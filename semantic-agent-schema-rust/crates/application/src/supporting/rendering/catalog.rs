//! カタログ。デザインシステム（x-view が design-system のインスタンス）を描くときの、テンプレートに渡す値を作る。
//! テンプレートは基盤が持つ。値は、デザインシステムのインスタンス ・ 契約のスキーマの x-prompt ・
//! 解いたデザイントークン ・ 文字と地の組の結果から作る。

use serde_json::{Value, json};

use super::contrast::{Mode, PairResult, format_ratio};
use super::tokens::{Token, css_of, ordered_keys};

const LIGHT_PREFIX: &str = "color.light.";
const DARK_PREFIX: &str = "color.dark.";

/// カタログの値。`design_system` はインスタンス、`schema` は design-system のスキーマの文字列、
/// `tokens` は解いたトークン、`order` はトークンの名前の書かれた順、`results` は文字と地の組の結果。
pub(super) fn catalog_of(
    design_system: &Value,
    schema: &str,
    tokens: &[Token],
    order: &[String],
    results: &[PairResult],
) -> Value {
    let root: Value = serde_json::from_str(schema).unwrap_or(Value::Null);
    let root_prompt = &root["x-prompt"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();

    let mut sorted: Vec<&Token> = tokens.iter().collect();
    sorted.sort_by_key(|token| {
        order
            .iter()
            .position(|name| *name == token.name)
            .unwrap_or(order.len())
    });
    let by_name = |name: &str| sorted.iter().find(|t| t.name == name).copied();

    let mut colors: Vec<Value> = Vec::new();
    let mut shown: Vec<String> = Vec::new();
    let mut typography: Vec<Value> = Vec::new();
    let mut spaces: Vec<Value> = Vec::new();
    for token in &sorted {
        let name = token.name.as_str();
        let short = name
            .strip_prefix(LIGHT_PREFIX)
            .or_else(|| name.strip_prefix(DARK_PREFIX));
        match (token.kind.as_str(), short) {
            ("color", Some(short)) => {
                if shown.iter().any(|seen| seen == short) {
                    continue; // 明と暗は同じ名前の行に載せる
                }
                shown.push(short.to_owned());
                let light = by_name(&format!("{LIGHT_PREFIX}{short}"));
                let dark = by_name(&format!("{DARK_PREFIX}{short}"));
                let description = light
                    .map(|t| t.description.clone())
                    .filter(|d| !d.is_empty())
                    .or_else(|| dark.map(|t| t.description.clone()))
                    .unwrap_or_default();
                colors.push(json!({
                    "name": short,
                    "description": description,
                    "light": light.map(|t| css_of(&t.kind, &t.value)).unwrap_or_default(),
                    "hasLight": light.is_some(),
                    "dark": dark.map(|t| css_of(&t.kind, &t.value)).unwrap_or_default(),
                    "hasDark": dark.is_some(),
                }));
            }
            ("dimension", _) => spaces.push(json!({
                "name": name,
                "description": token.description,
                "css": css_of(&token.kind, &token.value),
            })),
            ("fontFamily" | "fontWeight" | "number", _) => typography.push(json!({
                "name": name,
                "type": token.kind,
                "description": token.description,
                "css": css_of(&token.kind, &token.value),
                "family": token.kind == "fontFamily",
                "weight": token.kind == "fontWeight",
            })),
            _ => {}
        }
    }

    let mode = |m: &Mode| {
        json!({
            "ratio": format_ratio(m.ratio),
            "pass": m.pass,
            "text": m.text_css,
            "background": m.background_css,
        })
    };
    let contrast: Vec<Value> = results
        .iter()
        .map(|r| {
            json!({
                "text": r.pair.text,
                "background": r.pair.background,
                "use": r.pair.usage,
                "light": mode(&r.light),
                "dark": mode(&r.dark),
            })
        })
        .collect();

    let views = design_system["templates"].as_object();
    let templates: Vec<Value> = views
        .into_iter()
        .flatten()
        .map(|(view, file)| json!({"view": view, "file": file}))
        .collect();

    let mut fields = vec![field_of("（全体）", root_prompt)];
    let mut rules = rules_of("（全体）", root_prompt);
    for key in ordered_keys(schema, &["properties"]) {
        let prompt = &root["properties"][key.as_str()]["x-prompt"];
        if prompt.is_object() {
            fields.push(field_of(&key, prompt));
            rules.extend(rules_of(&key, prompt));
        }
    }

    let language = &design_system["templateLanguage"];
    json!({
        "name": text(&design_system["name"]),
        "definition": text(&root_prompt["meaning"]),
        "notation": format!("{} {}", text(&language["name"]), text(&language["version"])),
        "tokensFile": text(&design_system["tokens"]),
        "templateCount": views.map_or(0, serde_json::Map::len),
        "colors": colors,
        "contrast": contrast,
        "typography": typography,
        "spaces": spaces,
        "templates": templates,
        "fields": fields,
        "rules": rules,
    })
}

fn field_of(field: &str, prompt: &Value) -> Value {
    json!({
        "field": field,
        "meaning": prompt["meaning"].as_str().unwrap_or_default(),
        "when": prompt["when"].as_str().unwrap_or_default(),
    })
}

fn rules_of(field: &str, prompt: &Value) -> Vec<Value> {
    let examples = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .map(|example| match &example["value"] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect()
    };
    prompt["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|rule| {
            json!({
                "field": field,
                "id": rule["id"],
                "rule": rule["rule"],
                "check": rule["check"],
                "why": rule["why"],
                "good": examples(&rule["good"]),
                "bad": examples(&rule["bad"]),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supporting::rendering::tokens::resolve_tokens;

    const SCHEMA: &str = r#"{
  "x-prompt": {"meaning": "デザインシステムとは", "when": "いつ", "rules": [{"id": "r1", "rule": "規則", "why": "理由", "check": "確認", "good": [{"value": "良"}], "bad": []}]},
  "properties": {
    "templates": {"x-prompt": {"meaning": "テンプレート", "when": "いつ", "rules": []}},
    "name": {"x-prompt": {"meaning": "名前", "when": "いつ", "rules": []}}
  }
}"#;

    fn catalog() -> Value {
        let tokens = json!({
            "color": {"$type": "color",
                "light": {"ink": {"$value": {"colorSpace": "srgb", "components": [0, 0, 0], "hex": "#000000"}, "$description": "本文の色"}},
                "dark": {"ink": {"$value": {"colorSpace": "srgb", "components": [1, 1, 1], "hex": "#ffffff"}}}},
            "space": {"$type": "dimension", "gap": {"$value": {"value": 16, "unit": "px"}}},
            "font": {"body": {"$type": "fontFamily", "$value": "system-ui"}},
        });
        let resolved = resolve_tokens(&tokens, "t.tokens.json").unwrap();
        let design_system = json!({
            "name": "試験用", "templateLanguage": {"name": "minijinja", "version": "3.0.5"},
            "templates": {"memo": "templates/memo.html"}, "tokens": "t.tokens.json",
        });
        let order = vec!["font.body".to_owned(), "space.gap".to_owned()];
        catalog_of(&design_system, SCHEMA, &resolved.list, &order, &[])
    }

    #[test]
    fn 明と暗は_同じ名前の1行になり_説明は明を先に使う() {
        let value = catalog();
        assert_eq!(
            value["colors"],
            json!([{"name": "ink", "description": "本文の色", "light": "#000000", "hasLight": true, "dark": "#ffffff", "hasDark": true}])
        );
    }

    #[test]
    fn 型ごとに_書体と余白へ分かれる() {
        let value = catalog();
        assert_eq!(
            (
                value["typography"][0]["name"].clone(),
                value["typography"][0]["family"].clone(),
                value["spaces"][0]["css"].clone()
            ),
            (json!("font.body"), json!(true), json!("16px"))
        );
    }

    #[test]
    fn 記法とテンプレートの件数は_インスタンスから読む() {
        let value = catalog();
        assert_eq!(
            (
                value["notation"].clone(),
                value["templateCount"].clone(),
                value["templates"].clone()
            ),
            (
                json!("minijinja 3.0.5"),
                json!(1),
                json!([{"view": "memo", "file": "templates/memo.html"}])
            )
        );
    }

    #[test]
    fn 欄の説明は_全体のあと_スキーマに書かれた順で並ぶ() {
        let value = catalog();
        let names: Vec<&str> = value["fields"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["field"].as_str())
            .collect();
        assert_eq!(names, vec!["（全体）", "templates", "name"]);
    }

    #[test]
    fn 決まりは_良い例と悪い例を持つ() {
        let value = catalog();
        assert_eq!(
            value["rules"],
            json!([{"field": "（全体）", "id": "r1", "rule": "規則", "check": "確認", "why": "理由", "good": ["良"], "bad": []}])
        );
    }
}
