//! Failure の位置と、rejected イベントへの変換の試験。
//! シナリオ JSON の rejected の期待（tests/scenarios/）から代表を選び、実物の部品が返した失敗から、
//! 期待と同じイベントが出ることを確かめる。検査の関数は、問題の一覧を返す。

mod common;

use std::fs;
use std::path::Path as FsPath;

use common::TestDir;
use semantic_agent_schema_adapters::outbound::clock::SystemClock;
use semantic_agent_schema_adapters::outbound::patcher::JsonPatcher;
use semantic_agent_schema_adapters::rejection::{rejection_for, template_instruction};
use semantic_agent_schema_application::ports::Patcher;
use semantic_agent_schema_application::{
    CreateInput, Event, NextCommands, UpdateInput, create, update,
};
use semantic_agent_schema_domain::{ErrorCode, Failure, Path, Pointer, Reason, Violation};
use serde_json::Value;

const MEMO: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"定例会議\"\n}\n";

fn path(value: &str) -> Path {
    Path::new(value).unwrap()
}

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: semantic_agent_schema_application::Surface::Cli,
    }
}

/// シナリオ JSON から、`code` の rejected の期待（JSON Pointer → 値の組）を探す。
fn expected_rejection(scenario: &str, code: &str) -> Value {
    let file = FsPath::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/scenarios")
        .join(scenario);
    let scenario: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    scenario["steps"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|step| step["events"].as_array().unwrap().clone())
        .find(|event| event["/event"] == "rejected" && event["/code"] == code)
        .unwrap()
}

/// 期待の各項目（JSON Pointer → 値。`{"$prefix": …}` は先頭の一致）と違う所の一覧。
fn mismatches(actual: &Value, expected: &Value) -> Vec<String> {
    expected
        .as_object()
        .unwrap()
        .iter()
        .filter(|(pointer, wanted)| {
            let found = actual.pointer(pointer);
            match wanted.get("$prefix").and_then(Value::as_str) {
                Some(prefix) => !found
                    .and_then(Value::as_str)
                    .is_some_and(|text| text.starts_with(prefix)),
                None => found != Some(*wanted),
            }
        })
        .map(|(pointer, wanted)| {
            format!(
                "{pointer}: 期待 {wanted}、実際 {:?}",
                actual.pointer(pointer)
            )
        })
        .collect()
}

/// 失敗から拒否のイベントを作り、シナリオの期待と違う所の一覧を返す。`next` は期待のものを渡す。
fn rejection_mismatches(failure: Failure, scenario: &str, code: &str) -> Vec<String> {
    let expected = expected_rejection(scenario, code);
    let next = expected["/next"].as_str().unwrap_or("").to_owned();
    let actual = Event::Rejected(rejection_for(failure, next)).to_json();
    mismatches(&actual, &expected)
}

#[test]
fn 更新の結果が_スキーマに違反すると_シナリオの_rejected_と同じ位置が出る() {
    let dir = TestDir::new("reject-result-violation");
    create(
        &dir.lock(),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &mut dir.records(),
        &SystemClock,
        CreateInput {
            path: path("memo.json"),
            content: MEMO.as_bytes().to_vec(),
            reason: Reason::new("メモを作る"),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap();
    let failure = update(
        &dir.lock(),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &JsonPatcher,
        &mut dir.records(),
        &SystemClock,
        UpdateInput {
            path: path("memo.json"),
            patch: r#"[{"op": "replace", "path": "/title", "value": "", "reason": "空にする"}]"#
                .to_owned(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap_err();
    assert_eq!(
        rejection_mismatches(failure, "update/result-violation.json", "schema_violation"),
        Vec::<String>::new()
    );
}

#[test]
fn 適用できない差分は_シナリオの_rejected_と同じ位置が出る() {
    let failure = JsonPatcher
        .apply(
            MEMO.as_bytes(),
            r#"[{"op": "remove", "path": "/nothing", "reason": "無い位置を消す"}]"#,
        )
        .unwrap_err();
    assert_eq!(
        rejection_mismatches(
            failure,
            "update/patch-violation.json",
            "patch_not_applicable"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn 更新する文書が無いと_シナリオの_rejected_と同じ_code_と_next_が出る() {
    let dir = TestDir::new("reject-file-not-found");
    let failure = update(
        &dir.lock(),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &JsonPatcher,
        &mut dir.records(),
        &SystemClock,
        UpdateInput {
            path: path("missing.json"),
            patch: r#"[{"op": "replace", "path": "/title", "value": "週次会議", "reason": "週次になった"}]"#.to_owned(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap_err();
    assert_eq!(
        rejection_mismatches(failure, "update/file-not-found.json", "file_not_found"),
        Vec::<String>::new()
    );
}

#[test]
fn 必須の項目が無いと_根の位置と_required_のキーワードの位置が出る() {
    let dir = TestDir::new("reject-required");
    let failure = create(
        &dir.lock(),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &mut dir.records(),
        &SystemClock,
        CreateInput {
            path: path("memo.json"),
            content: b"{\"$schema\": \"urn:example:memo:v1\"}".to_vec(),
            reason: Reason::new("メモを作る"),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap_err();
    assert_eq!(
        rejection_mismatches(failure, "create/schema-violation.json", "schema_violation"),
        Vec::<String>::new()
    );
}

#[test]
fn 渡した差分が形に違反すると_シナリオの_instruction_の書き出しと位置が出る() {
    let violation = Violation::new(
        Pointer::new("/0").unwrap(),
        "urn:semantic-agent-schema:patch:v2#/items/allOf/0/then/required".to_owned(),
        "required: missing value".to_owned(),
    );
    let failure = Failure::schema_violation("渡した --patch の JSON", &violation);
    assert_eq!(
        rejection_mismatches(failure, "update/patch-violation.json", "schema_violation"),
        Vec::<String>::new()
    );
}

#[test]
fn 位置を持たない失敗の拒否は_位置のキーを持たない() {
    let failure = Failure::new(
        ErrorCode::NotInGit,
        "",
        "Git の外".to_owned(),
        "Git の中で実行する",
    );
    let event = Event::Rejected(rejection_for(failure, "next".to_owned())).to_json();
    assert_eq!(
        (
            event.get("instanceLocation"),
            event.get("absoluteKeywordLocation")
        ),
        (None, None)
    );
}

#[test]
fn 失敗が次にすることを持たなければ_error_codes_json_の定型文が_instruction_になる() {
    let failure = Failure::new(ErrorCode::NotInGit, "", "Git の外".to_owned(), "");
    let rejection = rejection_for(failure, "next".to_owned());
    assert_eq!(
        Some(rejection.instruction),
        template_instruction(ErrorCode::NotInGit)
    );
}

#[test]
fn 失敗が次にすることを持てば_それが_instruction_になる() {
    let failure = Failure::new(
        ErrorCode::NotInGit,
        "",
        "Git の外".to_owned(),
        "個別の直し方",
    );
    assert_eq!(
        rejection_for(failure, "next".to_owned()).instruction,
        "個別の直し方"
    );
}

/// 定型文を持たない code の一覧。
fn codes_without_template() -> Vec<String> {
    ErrorCode::ALL
        .into_iter()
        .filter(|code| template_instruction(*code).is_none())
        .map(|code| code.to_string())
        .collect()
}

#[test]
fn すべての_code_が_定型文を持つ() {
    assert_eq!(codes_without_template(), Vec::<String>::new());
}
