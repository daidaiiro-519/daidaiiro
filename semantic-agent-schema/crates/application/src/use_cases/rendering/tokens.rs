//! デザイントークン（Design Tokens Format Module 2025.10）の読み方。
//! JSON Schema で書けない決まり（グループから受け継ぐ `$type` ・ 別名の先が在るか ・ 輪になっていないか ・ 型が合うか）を確かめ、
//! 別名を解いた値の木と、トークンの並びを返す。型から CSS の文字列を作る決まりもここに置く。

use std::collections::BTreeMap;

use semantic_agent_schema_domain::{ErrorCode, Failure, Pointer};
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};

/// 解いたトークン 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    /// `a.b.c` の形の名前。
    pub name: String,
    /// tokens のファイルの中の位置（`/a/b/c`）。
    pub location: Pointer,
    /// 決まった型（`$type`）。
    pub kind: String,
    /// 別名を解いた値。
    pub value: Value,
    /// 値が別名だったか。
    pub alias: bool,
    /// 型を自分の `$type` でなく、グループから受け継いだか。
    pub inherited: bool,
    /// `$description`。無ければ空。
    pub description: String,
}

/// 別名を解く前のトークン。
struct Raw {
    segments: Vec<String>,
    own_type: Option<String>,
    inherited_type: Option<String>,
    value: Value,
    description: String,
}

/// `$` で始まる性質（`$type` など）は、トークンの名前ではない。`$root` だけは名前として読む。
fn is_property(key: &str) -> bool {
    key.starts_with('$') && key != "$root"
}

fn collect(
    node: &Value,
    at: &mut Vec<String>,
    inherited: Option<&str>,
    found: &mut BTreeMap<String, Raw>,
) {
    let Some(object) = node.as_object() else {
        return;
    };
    let inherited = object.get("$type").and_then(Value::as_str).or(inherited);
    for (key, child) in object {
        let Some(child_object) = child.as_object() else {
            continue;
        };
        if is_property(key) {
            continue;
        }
        at.push(key.clone());
        match child_object.get("$value") {
            Some(value) => {
                found.insert(
                    at.join("."),
                    Raw {
                        segments: at.clone(),
                        own_type: child_object
                            .get("$type")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        inherited_type: inherited.map(str::to_owned),
                        value: value.clone(),
                        description: child_object
                            .get("$description")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    },
                );
            }
            None => collect(child, at, inherited, found),
        }
        at.pop();
    }
}

/// 値が `{group.token}` の形の別名なら、その名前。
fn alias_target(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    let inner = text.strip_prefix('{')?.strip_suffix('}')?;
    (!inner.is_empty() && !inner.contains(['{', '}'])).then_some(inner)
}

struct Resolver<'a> {
    /// 失敗の文面に入れる、デザイントークンのファイルの path。
    file: &'a str,
    tokens: &'a BTreeMap<String, Raw>,
}

impl Resolver<'_> {
    fn pointer(raw: &Raw, with_value: bool) -> Pointer {
        let value = with_value.then_some("$value");
        Pointer::from_tokens(raw.segments.iter().map(String::as_str).chain(value))
    }

    fn alias_failure(&self, raw: &Raw, message: String) -> Failure {
        let location = Self::pointer(raw, true);
        Failure::new(
            ErrorCode::TokenAliasInvalid,
            self.file,
            format!("{} の {location}：{message}", self.file),
            "",
        )
        .with_instance_location(location)
    }

    /// 名前のトークンの型と、別名を解いた値。`visiting` は、たどっている別名の名前の並び（輪を見つけるため）。
    fn resolve(&self, key: &str, visiting: &[String]) -> Result<Token, Failure> {
        let raw = &self.tokens[key];
        let declared = raw.own_type.clone().or_else(|| raw.inherited_type.clone());
        let Some(target) = alias_target(&raw.value) else {
            let Some(kind) = declared else {
                let location = Self::pointer(raw, false);
                return Err(Failure::new(
                    ErrorCode::SchemaViolation,
                    self.file,
                    format!(
                        "{} の {location}：{key} の型が決まらない（$type もグループの $type も無い）",
                        self.file
                    ),
                    &format!(
                        "{} の {location} に $type を書くか、グループに $type を書く",
                        self.file
                    ),
                )
                .with_instance_location(location));
            };
            return Ok(Token {
                name: key.to_owned(),
                location: Self::pointer(raw, false),
                kind,
                value: raw.value.clone(),
                alias: false,
                inherited: raw.own_type.is_none(),
                description: raw.description.clone(),
            });
        };
        if visiting.iter().any(|name| name == key) {
            let chain: Vec<&str> = visiting
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(key))
                .collect();
            return Err(
                self.alias_failure(raw, format!("別名が輪になっている：{}", chain.join(" → ")))
            );
        }
        if !self.tokens.contains_key(target) {
            return Err(self.alias_failure(
                raw,
                format!("{{{target}}} は在るトークンでない（無いか、グループを指す）"),
            ));
        }
        let mut next: Vec<String> = visiting.to_vec();
        next.push(key.to_owned());
        let resolved = self.resolve(target, &next).map_err(|failure| {
            // 別名の先の違反は、先のトークンが自分で出すので、ここでは別名の位置だけを示す
            if visiting.is_empty() && failure.code() == ErrorCode::TokenAliasInvalid {
                self.alias_failure(
                    raw,
                    format!("{{{target}}} を解けない：{}", failure.message()),
                )
            } else {
                failure
            }
        })?;
        if let Some(declared) = declared
            && declared != resolved.kind
        {
            return Err(self.alias_failure(
                raw,
                format!(
                    "{key} の型 {declared} と、別名の先 {{{target}}} の型 {} が違う",
                    resolved.kind
                ),
            ));
        }
        Ok(Token {
            name: key.to_owned(),
            location: Self::pointer(raw, false),
            kind: resolved.kind,
            value: resolved.value,
            alias: true,
            inherited: raw.own_type.is_none(),
            description: raw.description.clone(),
        })
    }
}

/// 解いたデザイントークン。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Resolved {
    /// 別名を解いた値の木。トークンは css を持つオブジェクトで、テンプレートの `tokens` になる。
    pub tree: Value,
    /// トークンの並び（名前の順）。
    pub list: Vec<Token>,
}

/// 別名を解く。別名の違反は `token_alias_invalid`、型が決まらないトークンは `schema_violation`。
/// 違反は、見つけたものをすべて返す。`file` は、失敗の文面に入れるデザイントークンのファイルの path。
pub(super) fn resolve_tokens(tokens: &Value, file: &str) -> Result<Resolved, Vec<Failure>> {
    let mut found = BTreeMap::new();
    collect(tokens, &mut Vec::new(), None, &mut found);
    let resolver = Resolver {
        file,
        tokens: &found,
    };
    let (resolved, failures): (Vec<_>, Vec<_>) = found
        .keys()
        .map(|key| resolver.resolve(key, &[]))
        .partition(Result::is_ok);
    if !failures.is_empty() {
        return Err(failures.into_iter().filter_map(Result::err).collect());
    }
    let list: Vec<Token> = resolved.into_iter().filter_map(Result::ok).collect();
    let by_name: BTreeMap<&str, &Token> = list.iter().map(|t| (t.name.as_str(), t)).collect();
    let tree = tree_of(tokens, &mut Vec::new(), &by_name);
    Ok(Resolved { tree, list })
}

fn tree_of(node: &Value, at: &mut Vec<String>, resolved: &BTreeMap<&str, &Token>) -> Value {
    let mut out = Map::new();
    for (key, child) in node.as_object().into_iter().flatten() {
        if is_property(key) || !child.is_object() {
            continue;
        }
        at.push(key.clone());
        let entry = match resolved.get(at.join(".").as_str()) {
            Some(token) => with_css(token),
            None => tree_of(child, at, resolved),
        };
        at.pop();
        out.insert(key.clone(), entry);
    }
    Value::Object(out)
}

/// トークンの値に css と description を足したオブジェクト。値がオブジェクトの型（color ・ dimension ・ duration）は
/// その値の欄をそのまま持ち、ほかの型は `value` に値を持つ。
fn with_css(token: &Token) -> Value {
    let css = css_of(&token.kind, &token.value);
    let mut out = Map::new();
    match token.value.as_object() {
        Some(object) => out.extend(object.clone()),
        None => {
            out.insert("value".to_owned(), token.value.clone());
        }
    }
    out.insert("css".to_owned(), json!(css));
    out.insert("description".to_owned(), json!(token.description));
    Value::Object(out)
}

/// fontWeight の名前から数への対応（Design Tokens Format Module 2025.10 の 8.4 の表）。
fn font_weight(name: &str) -> &'static str {
    match name {
        "thin" | "hairline" => "100",
        "extra-light" | "ultra-light" => "200",
        "light" => "300",
        "normal" | "regular" | "book" => "400",
        "medium" => "500",
        "semi-bold" | "demi-bold" => "600",
        "bold" => "700",
        "extra-bold" | "ultra-bold" => "800",
        "black" | "heavy" => "900",
        "extra-black" | "ultra-black" => "950",
        _ => "",
    }
}

/// hex が使えない色の、色空間から CSS Color 4 の関数への対応。無い色空間は `color(<色空間> …)` で書く。
fn color_function(space: &str) -> Option<&'static str> {
    match space {
        "hsl" => Some("hsl"),
        "hwb" => Some("hwb"),
        "lab" => Some("lab"),
        "lch" => Some("lch"),
        "oklab" => Some("oklab"),
        "oklch" => Some("oklch"),
        _ => None,
    }
}

/// JSON の値を、引用符なしの文字列にする（数は書かれた形のまま）。
fn json_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// トークンの型から、値を CSS の文字列にする。dimension と duration は数と単位、color は hex（alpha が 1 でないときは
/// CSS Color 4 の関数）、fontFamily は空白を含む名前を引用符で囲んで「, 」でつなぎ、fontWeight は数、
/// cubicBezier は `cubic-bezier(…)`、number は数。
pub(super) fn css_of(kind: &str, value: &Value) -> String {
    match kind {
        "dimension" | "duration" => format!(
            "{}{}",
            json_text(&value["value"]),
            value["unit"].as_str().unwrap_or_default()
        ),
        "color" => color_css(value),
        "fontFamily" => {
            let names: Vec<&Value> = match value.as_array() {
                Some(items) => items.iter().collect(),
                None => vec![value],
            };
            names
                .into_iter()
                .map(|name| {
                    let name = name.as_str().unwrap_or_default();
                    if name.contains([' ', '\t']) {
                        format!("\"{}\"", name.replace('"', "\\\""))
                    } else {
                        name.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        }
        "fontWeight" => match value.as_str() {
            Some(name) => font_weight(name).to_owned(),
            None => json_text(value),
        },
        "cubicBezier" => format!(
            "cubic-bezier({})",
            value
                .as_array()
                .into_iter()
                .flatten()
                .map(json_text)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        _ => json_text(value),
    }
}

/// 色のトークンの値を CSS の色にする。alpha が 1 で hex があれば hex を、なければ色空間の関数か `color()` で書く。
fn color_css(value: &Value) -> String {
    let alpha = value.get("alpha");
    let opaque = alpha.is_none_or(|a| a.as_f64() == Some(1.0));
    if opaque && let Some(hex) = value["hex"].as_str() {
        return hex.to_owned();
    }
    let space = value["colorSpace"].as_str().unwrap_or_default();
    let components = value["components"]
        .as_array()
        .into_iter()
        .flatten()
        .map(json_text)
        .collect::<Vec<_>>()
        .join(" ");
    let body = match alpha {
        Some(alpha) if !opaque => format!("{components} / {}", json_text(alpha)),
        _ => components,
    };
    match color_function(space) {
        Some(function) => format!("{function}({body})"),
        None => format!("color({space} {body})"),
    }
}

/// JSON のオブジェクトのキーを書かれた順に持つ木。`serde_json::Value` は順を持たないので、順が要るときだけ使う。
enum Ordered {
    Object(Vec<(String, Ordered)>),
    Other,
}

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(OrderedVisitor)
    }
}

/// オブジェクトだけキーの順を持ち、配列 ・ 文字列 ・ 数などは、順に関係ないので読み捨てる。
struct OrderedVisitor;

impl<'de> Visitor<'de> for OrderedVisitor {
    type Value = Ordered;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON の値")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry::<String, Ordered>()? {
            entries.push(entry);
        }
        Ok(Ordered::Object(entries))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Ordered, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Ordered::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }

    fn visit_str<E>(self, _: &str) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }

    fn visit_unit<E>(self) -> Result<Ordered, E> {
        Ok(Ordered::Other)
    }
}

fn parse_ordered(text: &str) -> Option<Ordered> {
    serde_json::from_str(text).ok()
}

/// デザイントークンのファイルの、トークンの名前（`a.b` の形）を書かれた順で返す。読めなければ空。
pub(super) fn token_order(content: &str) -> Vec<String> {
    fn walk(node: &Ordered, prefix: &str, names: &mut Vec<String>) {
        let Ordered::Object(entries) = node else {
            return;
        };
        for (key, child) in entries.iter().filter(|(key, _)| !is_property(key)) {
            let Ordered::Object(fields) = child else {
                continue;
            };
            if fields.iter().any(|(field, _)| field == "$value") {
                names.push(format!("{prefix}{key}"));
            } else {
                walk(child, &format!("{prefix}{key}."), names);
            }
        }
    }
    let mut names = Vec::new();
    if let Some(root) = parse_ordered(content) {
        walk(&root, "", &mut names);
    }
    names
}

/// JSON のオブジェクトの、`keys` をたどった先のオブジェクトのキーを、書かれた順で返す。たどれなければ空。
pub(super) fn ordered_keys(content: &str, keys: &[&str]) -> Vec<String> {
    let mut node = parse_ordered(content);
    for key in keys {
        node = match node {
            Some(Ordered::Object(entries)) => entries
                .into_iter()
                .find(|(name, _)| name == key)
                .map(|(_, child)| child),
            _ => None,
        };
    }
    match node {
        Some(Ordered::Object(entries)) => entries.into_iter().map(|(key, _)| key).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolved(tokens: &Value) -> Resolved {
        resolve_tokens(tokens, "t.tokens.json").expect("解けるトークン")
    }

    fn failures(tokens: &Value) -> Vec<(ErrorCode, String)> {
        resolve_tokens(tokens, "t.tokens.json")
            .expect_err("解けないトークン")
            .iter()
            .map(|f| {
                (
                    f.code(),
                    f.instance_location()
                        .map(|p| p.as_str().to_owned())
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    #[test]
    fn 別名は先の値に解け_css_は先から作る() {
        let tokens = json!({
            "color": {"$type": "color", "base": {"$value": {"colorSpace": "srgb", "components": [0.8, 0, 0], "hex": "#cc0000"}}, "accent": {"$value": "{color.base}"}},
        });
        let tree = resolved(&tokens).tree;
        assert_eq!(
            (
                tree["color"]["accent"]["css"].clone(),
                tree["color"]["accent"]["hex"].clone()
            ),
            (json!("#cc0000"), json!("#cc0000"))
        );
    }

    #[test]
    fn 先が無い別名は_別名の位置で_token_alias_invalid() {
        let tokens = json!({"color": {"$type": "color", "accent": {"$value": "{color.primary}"}}});
        assert_eq!(
            failures(&tokens),
            vec![(
                ErrorCode::TokenAliasInvalid,
                "/color/accent/$value".to_owned()
            )]
        );
    }

    #[test]
    fn 輪になった別名は_輪の中のトークンごとに返る() {
        let tokens =
            json!({"n": {"$type": "number", "a": {"$value": "{n.b}"}, "b": {"$value": "{n.a}"}}});
        assert_eq!(
            failures(&tokens),
            vec![
                (ErrorCode::TokenAliasInvalid, "/n/a/$value".to_owned()),
                (ErrorCode::TokenAliasInvalid, "/n/b/$value".to_owned()),
            ]
        );
    }

    #[test]
    fn グループを指す別名は_token_alias_invalid() {
        let tokens = json!({"n": {"$type": "number", "a": {"$value": 1}}, "m": {"$type": "number", "b": {"$value": "{n}"}}});
        assert_eq!(
            failures(&tokens),
            vec![(ErrorCode::TokenAliasInvalid, "/m/b/$value".to_owned())]
        );
    }

    #[test]
    fn 別名の型と先の型が違えば_token_alias_invalid() {
        let tokens = json!({
            "c": {"$type": "color", "base": {"$value": {"colorSpace": "srgb", "components": [0, 0, 0]}}},
            "s": {"$type": "dimension", "large": {"$value": "{c.base}"}},
        });
        assert_eq!(
            failures(&tokens),
            vec![(ErrorCode::TokenAliasInvalid, "/s/large/$value".to_owned())]
        );
    }

    #[test]
    fn 型が決まらないトークンは_schema_violation() {
        let tokens = json!({"g": {"t": {"$value": 1}}});
        assert_eq!(
            failures(&tokens),
            vec![(ErrorCode::SchemaViolation, "/g/t".to_owned())]
        );
    }

    #[test]
    fn グループの_type_を受け継いだトークンは_inherited_になる() {
        let tokens = json!({"g": {"$type": "number", "a": {"$value": 1}, "b": {"$type": "number", "$value": 2}}});
        let list = resolved(&tokens).list;
        assert_eq!(
            list.iter()
                .map(|t| (t.name.as_str(), t.inherited))
                .collect::<Vec<_>>(),
            vec![("g.a", true), ("g.b", false)]
        );
    }

    #[test]
    fn 値が数のトークンは_value_と_css_を持ち_オブジェクトの値は欄をそのまま持つ() {
        let tokens = json!({
            "r": {"$type": "number", "$value": 1.5},
            "s": {"$type": "dimension", "$value": {"value": 4, "unit": "px"}},
        });
        let tree = resolved(&tokens).tree;
        assert_eq!(
            (
                &tree["r"]["value"],
                &tree["r"]["css"],
                &tree["s"]["value"],
                &tree["s"]["unit"],
                &tree["s"]["css"]
            ),
            (
                &json!(1.5),
                &json!("1.5"),
                &json!(4),
                &json!("px"),
                &json!("4px")
            )
        );
    }

    fn css_cases() -> Vec<(&'static str, Value, &'static str)> {
        vec![
            ("dimension", json!({"value": 10, "unit": "px"}), "10px"),
            ("dimension", json!({"value": 0.5, "unit": "rem"}), "0.5rem"),
            ("duration", json!({"value": 200, "unit": "ms"}), "200ms"),
            (
                "color",
                json!({"colorSpace": "srgb", "components": [0.8, 0, 0], "hex": "#cc0000"}),
                "#cc0000",
            ),
            (
                "color",
                json!({"colorSpace": "srgb", "components": [0, 0, 0], "hex": "#000000", "alpha": 0.5}),
                "color(srgb 0 0 0 / 0.5)",
            ),
            (
                "color",
                json!({"colorSpace": "srgb", "components": [0, 0, 0], "hex": "#000000", "alpha": 1}),
                "#000000",
            ),
            (
                "color",
                json!({"colorSpace": "hsl", "components": ["none", 0, 100]}),
                "hsl(none 0 100)",
            ),
            (
                "color",
                json!({"colorSpace": "display-p3", "components": [1, 0, 0.5]}),
                "color(display-p3 1 0 0.5)",
            ),
            (
                "color",
                json!({"colorSpace": "oklch", "components": [0.7, 0.1, 250], "alpha": 0.8}),
                "oklch(0.7 0.1 250 / 0.8)",
            ),
            (
                "fontFamily",
                json!(["Comic Sans MS", "sans-serif"]),
                "\"Comic Sans MS\", sans-serif",
            ),
            ("fontFamily", json!("Menlo"), "Menlo"),
            ("fontWeight", json!("semi-bold"), "600"),
            ("fontWeight", json!(850), "850"),
            (
                "cubicBezier",
                json!([0.5, 0, 1, 1]),
                "cubic-bezier(0.5, 0, 1, 1)",
            ),
            ("number", json!(1.5), "1.5"),
        ]
    }

    fn css_differences() -> Vec<String> {
        css_cases()
            .into_iter()
            .filter_map(|(kind, value, want)| {
                let got = css_of(kind, &value);
                (got != want).then(|| format!("{kind} {value}: 期待 {want} ／ 実際 {got}"))
            })
            .collect()
    }

    #[test]
    fn 型ごとの_css_の表と一致する() {
        assert_eq!(css_differences(), Vec::<String>::new());
    }

    #[test]
    fn トークンの名前は書かれた順で返る() {
        let text = r#"{"$schema": "x", "z": {"$type": "number", "b": {"$value": 1}, "a": {"$value": 2}}, "c": {"$type": "number", "$value": 3}}"#;
        assert_eq!(token_order(text), vec!["z.b", "z.a", "c"]);
    }

    #[test]
    fn キーは書かれた順で返る() {
        let text = r#"{"properties": {"name": {}, "contrast": {}, "tokens": []}}"#;
        assert_eq!(
            ordered_keys(text, &["properties"]),
            vec!["name", "contrast", "tokens"]
        );
    }
}
