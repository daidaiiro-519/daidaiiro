//! domain の ErrorCode と ids が、公開された言葉（published-language/）の一覧と一致することを確かめる。
//! 検査の関数は、問題の一覧を返す。空なら通る。

use std::collections::BTreeSet;

use semantic_agent_schema_domain::{ErrorCode, ids};
use serde_json::Value;

const ERROR_CODES_JSON: &str = include_str!("../../../published-language/error-codes.json");
const IDS_JSON: &str = include_str!("../../../published-language/ids.json");

fn listed_codes() -> BTreeSet<String> {
    let value: Value = serde_json::from_str(ERROR_CODES_JSON).unwrap();
    value["codes"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn listed_ids() -> BTreeSet<(String, String)> {
    let value: Value = serde_json::from_str(IDS_JSON).unwrap();
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, id)| (name.clone(), id.as_str().unwrap().to_owned()))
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
fn errorcode_の全値は_error_codes_json_の_code_と一致する() {
    assert_eq!(
        differences(&domain_codes(&ErrorCode::ALL), &listed_codes()),
        Vec::<String>::new()
    );
}

#[test]
fn ids_の定数は_ids_json_の_id_と一致する() {
    assert_eq!(
        id_differences(&ids::ALL, &listed_ids()),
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
    let mut changed = ids::ALL;
    changed[0].1 = "urn:semantic-agent-schema:abstract:v2";
    assert_eq!(id_differences(&changed, &listed_ids()).len(), 2);
}
