//! domain の ErrorCode と ids が、公開された言葉（published-language/）のスキーマと一致することを確かめる。
//! 検査の関数は、問題の一覧を返す。空なら通る。

use std::collections::BTreeSet;

use semantic_agent_schema_domain::{ErrorCode, JudgedBy, Verdict, ids};
use serde_json::Value;

const ERROR_CODE_JSON: &str = include_str!("../../../published-language/error-code.schema.json");
const JUDGMENT_RESPONSE_JSON: &str =
    include_str!("../../../published-language/judgment-response.schema.json");
const EVENT_JSON: &str = include_str!("../../../published-language/event.schema.json");

fn listed_codes() -> BTreeSet<String> {
    listed_consts(ERROR_CODE_JSON, "/oneOf")
}

/// 各スキーマのファイル（名前は `.schema.json` の手前）。
const SCHEMA_FILES: [(&str, &str); 13] = [
    (
        "abstract",
        include_str!("../../../published-language/abstract.schema.json"),
    ),
    (
        "arguments",
        include_str!("../../../published-language/arguments.schema.json"),
    ),
    (
        "design-system",
        include_str!("../../../published-language/design-system.schema.json"),
    ),
    (
        "design-tokens",
        include_str!("../../../published-language/design-tokens.schema.json"),
    ),
    (
        "dialect",
        include_str!("../../../published-language/dialect.schema.json"),
    ),
    (
        "error-code",
        include_str!("../../../published-language/error-code.schema.json"),
    ),
    (
        "event",
        include_str!("../../../published-language/event.schema.json"),
    ),
    (
        "judgment-response",
        include_str!("../../../published-language/judgment-response.schema.json"),
    ),
    (
        "patch",
        include_str!("../../../published-language/patch.schema.json"),
    ),
    (
        "prompt",
        include_str!("../../../published-language/prompt.schema.json"),
    ),
    (
        "search-response",
        include_str!("../../../published-language/search-response.schema.json"),
    ),
    (
        "shared-definitions",
        include_str!("../../../published-language/shared-definitions.schema.json"),
    ),
    (
        "vocabulary",
        include_str!("../../../published-language/vocabulary.schema.json"),
    ),
];

/// 各スキーマのファイルのルートの `$id`。
fn listed_ids() -> BTreeSet<(String, String)> {
    SCHEMA_FILES
        .iter()
        .map(|(name, text)| {
            let schema: Value = serde_json::from_str(text).unwrap();
            (
                (*name).to_owned(),
                schema["$id"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// 差を `domain のみ: x` ・ `一覧のみ: x` で返す。
fn differences(domain: &BTreeSet<String>, listed: &BTreeSet<String>) -> Vec<String> {
    domain
        .difference(listed)
        .map(|item| format!("domain のみ: {item}"))
        .chain(
            listed
                .difference(domain)
                .map(|item| format!("一覧のみ: {item}")),
        )
        .collect()
}

fn domain_codes(codes: &[ErrorCode]) -> BTreeSet<String> {
    codes.iter().map(|code| code.as_str().to_owned()).collect()
}

fn id_differences(domain: &[(&str, &str)], listed: &BTreeSet<(String, String)>) -> Vec<String> {
    let domain: BTreeSet<String> = domain
        .iter()
        .map(|(name, id)| format!("{name} = {id}"))
        .collect();
    let listed: BTreeSet<String> = listed
        .iter()
        .map(|(name, id)| format!("{name} = {id}"))
        .collect();
    differences(&domain, &listed)
}

#[test]
fn errorcode_の全値は_error_code_スキーマの列挙と一致する() {
    assert_eq!(
        differences(&domain_codes(&ErrorCode::ALL), &listed_codes()),
        Vec::<String>::new()
    );
}

#[test]
fn ids_の定数は_各スキーマの_id_と一致する() {
    assert_eq!(
        id_differences(&ids::SCHEMA_NAMES_AND_IDS, &listed_ids()),
        Vec::<String>::new()
    );
}

#[test]
fn errorcode_を1つ欠くと不一致が見つかる() {
    let without_first = domain_codes(&ErrorCode::ALL[1..]);
    assert_eq!(
        differences(&without_first, &listed_codes()),
        vec!["一覧のみ: arguments_invalid".to_owned()]
    );
}

#[test]
fn ids_の定数を1つ変えると不一致が見つかる() {
    let mut changed = ids::SCHEMA_NAMES_AND_IDS;
    changed[0].1 = "urn:semantic-agent-schema:abstract:v3";
    assert_eq!(id_differences(&changed, &listed_ids()).len(), 2);
}

/// スキーマの `oneOf` の各要素の `const` の値の集まり。
fn listed_consts(schema: &str, pointer: &str) -> BTreeSet<String> {
    let value: Value = serde_json::from_str(schema).unwrap();
    value
        .pointer(pointer)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["const"].as_str().unwrap().to_owned())
        .collect()
}

/// スキーマの `enum` の値の集まり。
fn listed_enum(schema: &str, pointer: &str) -> BTreeSet<String> {
    let value: Value = serde_json::from_str(schema).unwrap();
    value
        .pointer(pointer)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn verdict_の全値は_judgment_response_の_verdict_と一致する() {
    let domain: BTreeSet<String> = Verdict::ALL.iter().map(|v| v.as_str().to_owned()).collect();
    let listed = listed_enum(
        JUDGMENT_RESPONSE_JSON,
        "/properties/judgments/items/properties/verdict/enum",
    );
    assert_eq!(differences(&domain, &listed), Vec::<String>::new());
}

#[test]
fn by_の全値は_event_の_judgment_の_by_と一致する() {
    let domain: BTreeSet<String> = JudgedBy::ALL
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    let listed = listed_enum(EVENT_JSON, "/$defs/judgment/properties/by/enum");
    assert_eq!(differences(&domain, &listed), Vec::<String>::new());
}

#[test]
fn event_の_rejected_の_code_は_error_code_スキーマを参照する() {
    let event: Value = serde_json::from_str(EVENT_JSON).unwrap();
    assert_eq!(
        event["$defs"]["rejected"]["properties"]["code"]["$ref"],
        ids::ERROR_CODE
    );
}

#[test]
fn errorcode_を1つ足して列挙に足さないと不一致が見つかる() {
    let mut domain = domain_codes(&ErrorCode::ALL);
    domain.insert("file_unmountable".to_owned());
    assert_eq!(
        differences(&domain, &listed_codes()),
        vec!["domain のみ: file_unmountable".to_owned()]
    );
}
