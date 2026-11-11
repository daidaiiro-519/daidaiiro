//! 具体スキーマの JSON から、x-prompt を持つサブスキーマを集める。
//! 位置（keyword location）は `#` から始まる JSON Pointer で書く。参照先の定義は、
//! prompt の response に `$defs` として取り込むので、`#/$defs/<$id>` の下に置いた位置で指す。

use semantic_agent_schema_domain::{ErrorCode, Failure, SchemaDefinition};
use serde_json::{Map, Value, json};

/// x-prompt を持つサブスキーマ 1 件。
#[derive(Debug, Clone, PartialEq)]
pub struct PromptSubschema {
    keyword_location: String,
    title: Option<String>,
    description: Option<String>,
    x_prompt: Value,
}

impl PromptSubschema {
    /// `#` から始まるサブスキーマの位置。
    pub fn keyword_location(&self) -> &str {
        &self.keyword_location
    }

    /// サブスキーマの title。
    pub(crate) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// サブスキーマの description。
    pub(crate) fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// x-prompt の rules に、この id の rule が在るか。
    pub(crate) fn has_rule(&self, rule_id: &str) -> bool {
        self.x_prompt
            .get("rules")
            .and_then(Value::as_array)
            .is_some_and(|rules| {
                rules
                    .iter()
                    .any(|rule| rule.get("id").and_then(Value::as_str) == Some(rule_id))
            })
    }

    /// x-prompt の meaning。
    pub(crate) fn meaning(&self) -> &str {
        self.x_prompt
            .get("meaning")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// x-prompt の rules（順のまま）。
    pub(crate) fn rules(&self) -> &[Value] {
        self.x_prompt
            .get("rules")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// x-prompt の rules のうち、この id の rule。
    pub(crate) fn rule(&self, rule_id: &str) -> Option<&Value> {
        self.rules()
            .iter()
            .find(|rule| rule.get("id").and_then(Value::as_str) == Some(rule_id))
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("keywordLocation".to_owned(), json!(self.keyword_location));
        if let Some(title) = &self.title {
            object.insert("title".to_owned(), json!(title));
        }
        if let Some(description) = &self.description {
            object.insert("description".to_owned(), json!(description));
        }
        object.insert("x-prompt".to_owned(), self.x_prompt.clone());
        Value::Object(object)
    }
}

/// 解析済みのスキーマ 1 件。`$id` と、JSON の値。
#[derive(Debug, Clone)]
pub(crate) struct Resource {
    pub id: String,
    pub value: Value,
}

impl Resource {
    pub(crate) fn parse(definition: &SchemaDefinition) -> Result<Self, Failure> {
        let value = serde_json::from_str(definition.content()).map_err(|error| {
            Failure::new(
                ErrorCode::InvalidJson,
                definition.id(),
                format!("{} が JSON として読めない（{error}）", definition.id()),
                "スキーマの JSON の文法を直す",
            )
        })?;
        Ok(Self {
            id: definition.id().to_owned(),
            value,
        })
    }
}

/// JSON Pointer の 1 つの要素を書く形にする（RFC 6901 の `~` と `/`）。
pub(crate) fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// 子のスキーマの持ち方。
#[derive(Clone, Copy)]
enum Kind {
    /// 子を 1 つ持つ。
    Single,
    /// 子を配列で持つ。
    List,
    /// 子を名前ごとに持つ。
    Named,
}

/// 子を歩くキーワードと順。properties の枝を先にたどり、then と else は後に置く。
const CHILDREN: [(&str, Kind); 21] = [
    ("properties", Kind::Named),
    ("patternProperties", Kind::Named),
    ("dependentSchemas", Kind::Named),
    ("prefixItems", Kind::List),
    ("items", Kind::Single),
    ("contains", Kind::Single),
    ("additionalProperties", Kind::Single),
    ("propertyNames", Kind::Single),
    ("allOf", Kind::List),
    ("anyOf", Kind::List),
    ("oneOf", Kind::List),
    ("not", Kind::Single),
    ("if", Kind::Single),
    ("then", Kind::Single),
    ("else", Kind::Single),
    ("unevaluatedItems", Kind::Single),
    ("unevaluatedProperties", Kind::Single),
    ("contentSchema", Kind::Single),
    ("$defs", Kind::Named),
    ("definitions", Kind::Named),
    ("dependencies", Kind::Named),
];

/// x-prompt を持つサブスキーマを、`resources` の順（先頭が具体スキーマ自身）に集める。
pub(crate) fn collect(resources: &[Resource]) -> Vec<PromptSubschema> {
    let mut found = Vec::new();
    for (index, resource) in resources.iter().enumerate() {
        let prefix = location_prefix(index, &resource.id);
        walk(&resource.value, "", &prefix, &mut found);
    }
    found
}

fn location_prefix(index: usize, id: &str) -> String {
    match index {
        0 => "#".to_owned(),
        _ => format!("#/$defs/{}", escape(id)),
    }
}

fn walk(node: &Value, pointer: &str, prefix: &str, found: &mut Vec<PromptSubschema>) {
    let Some(object) = node.as_object() else {
        return;
    };
    if let Some(x_prompt) = object.get("x-prompt").filter(|value| value.is_object()) {
        found.push(PromptSubschema {
            keyword_location: format!("{prefix}{pointer}"),
            title: string_of(object, "title"),
            description: string_of(object, "description"),
            x_prompt: x_prompt.clone(),
        });
    }
    for (keyword, kind) in CHILDREN {
        walk_children(object, keyword, kind, pointer, prefix, found);
    }
}

fn walk_children(
    object: &Map<String, Value>,
    keyword: &str,
    kind: Kind,
    pointer: &str,
    prefix: &str,
    found: &mut Vec<PromptSubschema>,
) {
    let Some(children) = object.get(keyword) else {
        return;
    };
    let base = format!("{pointer}/{}", escape(keyword));
    match (kind, children) {
        (Kind::Single, child) => walk(child, &base, prefix, found),
        (Kind::Named, Value::Object(map)) => {
            for (name, child) in map {
                walk(child, &format!("{base}/{}", escape(name)), prefix, found);
            }
        }
        (Kind::List, Value::Array(list)) => {
            for (index, child) in list.iter().enumerate() {
                walk(child, &format!("{base}/{index}"), prefix, found);
            }
        }
        (Kind::Named | Kind::List, _) => {}
    }
}

fn string_of(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// 評価の組のスキーマの位置（`$id#/…`。断片は百分率で符号化されうる）を、prompt の位置（`#/…`）にする。
/// 具体スキーマ自身の位置は `#/…`、参照先の定義の位置は `#/$defs/<$id>/…` になる。
pub(crate) fn keyword_location(root_id: &str, schema_location: &str) -> String {
    let (resource, fragment) = schema_location
        .split_once('#')
        .unwrap_or((schema_location, ""));
    let fragment = percent_decode(fragment);
    if resource == root_id {
        format!("#{fragment}")
    } else {
        format!("#/$defs/{}{fragment}", escape(resource))
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt() -> Value {
        json!({"meaning": "m", "rules": []})
    }

    fn resource(id: &str, value: Value) -> Resource {
        Resource {
            id: id.to_owned(),
            value,
        }
    }

    fn locations(resources: &[Resource]) -> Vec<String> {
        collect(resources)
            .iter()
            .map(|subschema| subschema.keyword_location().to_owned())
            .collect()
    }

    #[test]
    fn 枝と配列の要素と参照先の定義の_x_prompt_を_位置つきで集める() {
        let root = json!({
            "x-prompt": prompt(),
            "properties": {
                "due": {"oneOf": [{"x-prompt": prompt()}, {"x-prompt": prompt()}], "x-prompt": prompt()},
                "題名": {"x-prompt": prompt()},
                "items": {"items": {"properties": {"price": {"x-prompt": prompt()}}}}
            },
            "then": {"x-prompt": prompt()},
            "else": {"x-prompt": prompt()}
        });
        let shared = json!({"properties": {"a/b": {"x-prompt": prompt()}}});
        let found = locations(&[resource("urn:r", root), resource("urn:s", shared)]);
        assert_eq!(
            found,
            vec![
                "#",
                "#/properties/due",
                "#/properties/due/oneOf/0",
                "#/properties/due/oneOf/1",
                "#/properties/items/items/properties/price",
                "#/properties/題名",
                "#/then",
                "#/else",
                "#/$defs/urn:s/properties/a~1b",
            ]
        );
    }

    #[test]
    fn 評価の組の位置を_prompt_の位置にする() {
        let cases = [
            ("urn:r#", "#"),
            ("urn:r#/properties/title", "#/properties/title"),
            ("urn:r#/properties/%E9%A1%8C%E5%90%8D", "#/properties/題名"),
            ("urn:s#/properties/a", "#/$defs/urn:s/properties/a"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter(|(input, expected)| keyword_location("urn:r", input) != *expected)
            .map(|(input, _)| (*input).to_owned())
            .collect();
        assert_eq!(wrong, Vec::<String>::new());
    }
}
