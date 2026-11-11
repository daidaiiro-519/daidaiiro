//! コマンドと引数の一覧（help イベント）。説明は arguments.schema.json の description から作る。

use semantic_agent_schema_domain::ids;
use serde_json::{Value, json};

use crate::outbound::published_language::schema_by_id;

/// 引数のスキーマの `allOf` の `$ref` から、コマンドの定義の名前（コマンドの名前と同じ）を順に求める。
fn definitions(schema: &Value) -> Vec<String> {
    let Some(branches) = schema["allOf"].as_array() else {
        return Vec::new();
    };
    branches
        .iter()
        .filter_map(|branch| {
            Some(
                branch["then"]["$ref"]
                    .as_str()?
                    .rsplit('/')
                    .next()?
                    .to_owned(),
            )
        })
        .collect()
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
        if key == "command" {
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

/// help イベント。`filter` が空ならすべてのコマンド、空でなければ名前が一致するもの。
/// AI から使うときの入口の案内。記録を .git の下に書くので、AI の入口は利用者が登録した MCP のツールにする。
pub const ENTRY: &str = "AI から使うときは、この道具を、MCP のツールとして登録したものから使う（コマンドと同じ名前のツールがある）。記録は .git の下に書くので、.git を読み取り専用にするサンドボックスでは、シェルから打つと書けない。CLI は、人 ・ CI と、シェルから .git に書ける環境で使う";

pub fn help_event(filter: &str) -> Value {
    let schema: Value = schema_by_id(ids::ARGUMENTS)
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null);
    let commands: Vec<Value> = definitions(&schema)
        .into_iter()
        .filter(|name| filter.is_empty() || *name == filter)
        .map(|name| {
            let body = &schema["$defs"][name.as_str()];
            json!({
                "command": name,
                "description": body["description"].as_str().unwrap_or_default(),
                "arguments": arguments_of(body),
            })
        })
        .collect();
    json!({"event": "help", "instruction": ENTRY, "commands": commands})
}

/// version イベント。名前は実行ファイルの名前、版は Cargo のワークスペースの version。
pub fn version_event() -> Value {
    json!({"event": "version", "name": "semantic-agent-schema", "version": env!("CARGO_PKG_VERSION")})
}
