//! 埋め込んだスキーマが、published-language/ のスキーマのファイルの全件と一致し、`$id` で引けることを確かめる。
//! 検査の関数は、問題の一覧を返す。空なら通る。

use std::collections::BTreeSet;

use semantic_agent_schema_adapters::outbound::published_language as embedded;
use serde_json::Value;

/// published-language/ の各スキーマのファイルから、名前（`.schema.json` の手前）と、ルートの `$id` を取る。
fn listed_ids() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../published-language");
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            let name = file.strip_suffix(".schema.json")?.to_owned();
            let schema: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            Some((name, schema["$id"].as_str().unwrap().to_owned()))
        })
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
                .map(|name| format!("ファイルのみ: {name}")),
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
fn 埋め込んだスキーマの名前は_スキーマのファイルの全件と一致する() {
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
fn error_code_スキーマも埋め込まれている() {
    let schema = embedded::schema_by_name("error-code").unwrap();
    let value: Value = serde_json::from_str(schema).unwrap();
    assert!(!value["oneOf"].as_array().unwrap().is_empty());
}
