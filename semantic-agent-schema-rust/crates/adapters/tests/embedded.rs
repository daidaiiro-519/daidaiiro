//! 埋め込んだスキーマが、ids.json の全件と一致し、`$id` で引けることを確かめる。
//! 検査の関数は、問題の一覧を返す。空なら通る。

use std::collections::BTreeSet;

use semantic_agent_schema_adapters::published_language as embedded;
use serde_json::Value;

fn listed_ids() -> Vec<(String, String)> {
    let value: Value = serde_json::from_str(embedded::ids_json()).unwrap();
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, id)| (name.clone(), id.as_str().unwrap().to_owned()))
        .collect()
}

fn names_problems() -> Vec<String> {
    let embedded_names: BTreeSet<String> = embedded::schema_names().map(str::to_owned).collect();
    let listed: BTreeSet<String> = listed_ids().into_iter().map(|(name, _)| name).collect();
    embedded_names
        .difference(&listed)
        .map(|name| format!("埋め込みのみ: {name}"))
        .chain(
            listed
                .difference(&embedded_names)
                .map(|name| format!("ids.json のみ: {name}")),
        )
        .collect()
}

/// `$id` で引いたスキーマの本文のルートの `$id` が、引いた `$id` と同じでない所。
fn lookup_problems() -> Vec<String> {
    listed_ids()
        .into_iter()
        .filter_map(|(name, id)| {
            let by_id = embedded::schema_by_id(&id);
            let by_name = embedded::schema_by_name(&name);
            let parsed: Option<Value> = by_id.and_then(|text| serde_json::from_str(text).ok());
            let same_id = parsed.is_some_and(|schema| schema["$id"] == id.as_str());
            (!same_id || by_id != by_name || embedded::id_by_name(&name) != Some(id.as_str()))
                .then(|| format!("{name}: {id}"))
        })
        .collect()
}

#[test]
fn 埋め込んだスキーマの名前は_ids_json_の全件と一致する() {
    assert_eq!(names_problems(), Vec::<String>::new());
}

#[test]
fn 全件が_id_と名前で引け_本文の_id_と一致する() {
    assert_eq!(lookup_problems(), Vec::<String>::new());
}

#[test]
fn 無い_id_と名前は_none() {
    assert_eq!(
        (
            embedded::schema_by_id("urn:semantic-agent-schema:nothing:v1"),
            embedded::schema_by_name("nothing"),
            embedded::id_by_name("nothing"),
        ),
        (None, None, None)
    );
}

#[test]
fn error_codes_json_も埋め込まれている() {
    let value: Value = serde_json::from_str(embedded::error_codes_json()).unwrap();
    assert!(!value["codes"].as_object().unwrap().is_empty());
}
