//! 具体スキーマ（Concrete）の rule から、いまの評価の組を作る結合試験。
//! 評価は adapters の schemacheck（Validator の実装）、組の作成は domain の Concrete が受け持つ。
//! domain は adapters を知らないので、両方を使う試験は adapters 側に置く。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck;
use semantic_agent_schema_application::ports::Validator;
use semantic_agent_schema_domain::{Concrete, Document, Path, ids};
use serde_json::{Value, json};

const BRANCH: &str = "urn:test:branch:v1";

fn rule(id: &str, related: &[&str]) -> Value {
    json!({"id": id, "rule": "r", "why": "w", "check": "c",
        "related_fields": related, "bad": [], "good": [{"value": "x"}]})
}

fn prompt(rules: Vec<Value>) -> Value {
    json!({"meaning": "m", "when": "w", "rules": rules})
}

/// kind が a なら then の ra、b なら else の rb が当たる。名前が日本語の property の rule も持つ。
fn branching() -> Value {
    json!({
        "$schema": ids::ABSTRACT,
        "$id": BRANCH,
        "type": "object",
        "required": ["kind"],
        "properties": {
            "kind": {"enum": ["a", "b"]},
            "題名": {"type": "string", "x-prompt": prompt(vec![rule("title", &[])])}
        },
        "if": {"properties": {"kind": {"const": "a"}}},
        "then": {"x-prompt": prompt(vec![rule("ra", &["/kind"])])},
        "else": {"x-prompt": prompt(vec![rule("rb", &["/kind"])])}
    })
}

fn check_with(schema: &Value) -> SchemaCheck {
    SchemaCheck::new(vec![("branch.json".to_owned(), schema.to_string())]).unwrap()
}

fn document(value: &Value) -> Document {
    Document::new(Path::new("a.json").unwrap(), value.to_string().into_bytes())
}

/// 文書の評価から作った組を、(rule の id, 値の位置) の並びにする。
fn pairs_of(schema: &Value, instance: &Value) -> Vec<(String, String)> {
    let concrete = Concrete::new(schema, &[]).unwrap();
    let prompt_pairs = check_with(schema)
        .evaluate(BRANCH, &document(instance))
        .unwrap();
    let mut found: Vec<(String, String)> = concrete
        .pairs(&prompt_pairs)
        .iter()
        .map(|pair| {
            (
                pair.rule_id().to_owned(),
                pair.instance_location().to_string(),
            )
        })
        .collect();
    found.sort();
    found
}

fn owned(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// 表の 1 行。名前 ・ 文書 ・ 期待する (rule の id, 値の位置)。
type Case = (&'static str, Value, Vec<(String, String)>);

/// 期待と食い違った行の説明。空なら通った。
fn mismatches(cases: &[Case]) -> Vec<String> {
    cases
        .iter()
        .filter(|(_, instance, expected)| &pairs_of(&branching(), instance) != expected)
        .map(|(name, _, _)| (*name).to_owned())
        .collect()
}

#[test]
fn 枝が替わる具体スキーマでは_いまの評価で当たる_rule_だけの組が出る() {
    let cases = [
        (
            "kind が a は ra だけ",
            json!({"kind": "a"}),
            owned(&[("ra", "")]),
        ),
        (
            "kind が b は rb だけ",
            json!({"kind": "b"}),
            owned(&[("rb", "")]),
        ),
    ];
    assert_eq!(mismatches(&cases), Vec::<String>::new());
}

#[test]
fn 名前が日本語の_property_の_rule_も_評価の位置から引ける() {
    let cases = [(
        "題名がある文書",
        json!({"kind": "a", "題名": "x"}),
        owned(&[("ra", ""), ("title", "/題名")]),
    )];
    assert_eq!(mismatches(&cases), Vec::<String>::new());
}
