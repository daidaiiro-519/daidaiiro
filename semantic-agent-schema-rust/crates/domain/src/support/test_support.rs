//! 試験用の具体スキーマの組み立て。入力は試験の中で見える形（json!）で渡す。

use serde_json::{Value, json};

use crate::support::ids;

/// rule 1 件の JSON。`bad_keys` は bad の例の related のキー。
pub(crate) fn rule(id: &str, related: &[&str], bad_keys: &[&str]) -> Value {
    let related_of: serde_json::Map<String, Value> = bad_keys
        .iter()
        .map(|key| ((*key).to_owned(), json!("v")))
        .collect();
    json!({
        "id": id,
        "rule": "r",
        "why": "w",
        "check": "c",
        "related_fields": related,
        "bad": [{"value": "x", "related": related_of}],
        "good": [{"value": "y"}]
    })
}

pub(crate) fn prompt(rules: Vec<Value>) -> Value {
    json!({"meaning": "m", "when": "w", "rules": rules})
}

/// ルートに `root_rules`、`/properties/p` に `property_rules` を持つ具体スキーマ。
pub(crate) fn concrete(id: &str, root_rules: Vec<Value>, property_rules: Vec<Value>) -> Value {
    json!({
        "$schema": ids::ABSTRACT,
        "$id": id,
        "type": "object",
        "required": ["p"],
        "properties": {"p": {"type": "string", "x-prompt": prompt(property_rules)}},
        "x-prompt": prompt(root_rules)
    })
}

/// if/then/else で kind が a なら then の ra、b なら else の rb が当たる具体スキーマ。
pub(crate) fn branching(id: &str) -> Value {
    json!({
        "$schema": ids::ABSTRACT,
        "$id": id,
        "type": "object",
        "required": ["kind"],
        "properties": {"kind": {"enum": ["a", "b"]}},
        "if": {"properties": {"kind": {"const": "a"}}},
        "then": {"x-prompt": prompt(vec![rule("ra", &["/kind"], &[])])},
        "else": {"x-prompt": prompt(vec![rule("rb", &["/kind"], &[])])}
    })
}
