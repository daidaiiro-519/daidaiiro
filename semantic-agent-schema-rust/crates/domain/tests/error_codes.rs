//! ErrorCode が、公開された言葉の error-codes.json の code と過不足なく一致することを確かめる。

use std::collections::BTreeSet;

use semantic_agent_schema_domain::ErrorCode;

const ERROR_CODES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../adapters/schemas/error-codes.json"
));

#[test]
fn error_code_の一覧は_error_codes_json_の_code_と一致する() {
    let json: serde_json::Value = serde_json::from_str(ERROR_CODES_JSON).unwrap();
    let published: BTreeSet<&str> = json["codes"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let implemented: BTreeSet<&str> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();

    let only_published: Vec<_> = published.difference(&implemented).collect();
    let only_implemented: Vec<_> = implemented.difference(&published).collect();
    assert!(
        only_published.is_empty(),
        "JSON にだけある code: {only_published:?}"
    );
    assert!(
        only_implemented.is_empty(),
        "Rust にだけある code: {only_implemented:?}"
    );
    assert_eq!(ErrorCode::ALL.len(), implemented.len(), "ALL に重複がある");
}
