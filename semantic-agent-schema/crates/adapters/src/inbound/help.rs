//! コマンドと引数の一覧（help イベント）。説明は arguments.schema.json の description から作る。

use semantic_agent_schema_domain::ids;
use serde_json::{Value, json};

use crate::outbound::published_language::schema_by_id;

/// 引数のスキーマの `allOf` の `$ref` から、定義の名前と、コマンドの表示名を順に求める。
fn definitions(schema: &Value) -> Vec<(String, String)> {
    let Some(branches) = schema["allOf"].as_array() else {
        return Vec::new();
    };
    branches
        .iter()
        .filter_map(|branch| {
            let name = branch["then"]["$ref"].as_str()?.rsplit('/').next()?;
            Some((name.to_owned(), display_name(name)))
        })
        .collect()
}

/// 定義の名前 `semantic-create` を、表示名 `semantic create` にする。
fn display_name(definition: &str) -> String {
    match definition.strip_prefix("semantic-") {
        Some(rest) => format!("semantic {rest}"),
        None => definition.to_owned(),
    }
}

/// `designSystem` を `design-system` にする。
fn kebab(key: &str) -> String {
    key.chars().fold(String::new(), |mut out, c| {
        if c.is_uppercase() {
            out.push('-');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
        out
    })
}

fn description_of(property: &Value) -> String {
    property["description"]
        .as_str()
        .or_else(|| property["x-prompt"]["meaning"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn arguments_of(definition: &Value) -> Vec<Value> {
    let required: Vec<&str> = definition["required"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut positional = Vec::new();
    let mut flags: Vec<(String, Value)> = Vec::new();
    let empty = serde_json::Map::new();
    let properties = definition["properties"].as_object().unwrap_or(&empty);
    for (key, property) in properties {
        if key == "semantic" || key == "command" {
            continue;
        }
        let description = description_of(property);
        let is_required = required.contains(&key.as_str());
        if key == "paths" {
            let name = if property["maxItems"] == json!(1) {
                "<path>"
            } else {
                "<path>..."
            };
            positional
                .push(json!({"name": name, "description": description, "required": is_required}));
        } else {
            let name = format!("--{}", kebab(key));
            flags.push((
                name.clone(),
                json!({"name": name, "description": description, "required": is_required}),
            ));
        }
    }
    flags.sort_by(|a, b| a.0.cmp(&b.0));
    positional.extend(flags.into_iter().map(|(_, flag)| flag));
    positional
}

/// help イベント。`filter` が空ならすべてのコマンド、空でなければ表示名が一致するもの。
/// `semantic` だけなら、semantic のコマンドすべて。
pub fn help_event(filter: &str) -> Value {
    let schema: Value = schema_by_id(ids::ARGUMENTS)
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null);
    let wanted = |name: &str| {
        filter.is_empty()
            || name == filter
            || (filter == "semantic" && name.starts_with("semantic "))
    };
    let commands: Vec<Value> = definitions(&schema)
        .into_iter()
        .filter(|(_, name)| wanted(name))
        .map(|(definition, name)| {
            let body = &schema["$defs"][definition.as_str()];
            json!({
                "command": name,
                "description": body["description"].as_str().unwrap_or_default(),
                "arguments": arguments_of(body),
            })
        })
        .collect();
    json!({"event": "help", "commands": commands})
}

/// version イベント。名前は実行ファイルの名前、版は Cargo のワークスペースの version。
pub fn version_event() -> Value {
    json!({"event": "version", "name": "semantic-agent-schema", "version": env!("CARGO_PKG_VERSION")})
}
