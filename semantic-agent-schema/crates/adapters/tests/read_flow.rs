//! 読む操作の、代役を使わない試験。実際の recordstore（一時ディレクトリの SQLite）と、実際の schemacheck と、
//! 実際のファイルを使う Documents で、作成 → 検証 → 意味的な検証 → 記録の参照の流れを通す。
//! 試験ごとに別の一時ディレクトリを作る。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

mod common;

use common::TestDir;
use semantic_agent_schema_adapters::outbound::clock::SystemClock;
use semantic_agent_schema_application::ports::Records;
use semantic_agent_schema_application::{
    CreateInput, Event, JudgmentResponse, LogQuery, NextCommands, SearchCondition, SearchResponse,
    SemanticValidateInput, ValidateInput, create, log, receive_matches, search_by_conditions,
    search_requested, semantic_validate, validate,
};
use semantic_agent_schema_domain::{
    ContentHash, Failure, OperationId, Path, Pointer, Reason, ReceivedJudgment, Verdict,
};
use serde_json::{Value, json};

const CONTENT: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"定例会議\"\n}\n";

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: semantic_agent_schema_application::Surface::Cli,
    }
}

fn path() -> Path {
    Path::new("memo.json").unwrap()
}

fn created(dir: &TestDir) -> Vec<Event> {
    create(
        &dir.lock(),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &mut dir.records(),
        &SystemClock,
        CreateInput {
            path: path(),
            content: CONTENT.as_bytes().to_vec(),
            reason: Reason::new("メモを作る"),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap()
}

fn validated(dir: &TestDir) -> Result<Vec<Event>, Failure> {
    validate(
        &dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &mut dir.records(),
        &SystemClock,
        ValidateInput {
            path: path(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
}

fn judged(dir: &TestDir, hash: ContentHash, reason: &str) -> Result<Vec<Event>, Failure> {
    semantic_validate(
        &dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &mut dir.records(),
        &SystemClock,
        SemanticValidateInput {
            path: path(),
            response: JudgmentResponse {
                content_hash: hash,
                judgments: vec![ReceivedJudgment {
                    rule_id: "title-short".to_owned(),
                    instance_location: Pointer::new("/title").unwrap(),
                    verdict: Verdict::Verified,
                    reason: reason.to_owned(),
                }],
            },
            next_commands: next_commands(),
        },
    )
}

fn shown(events: &[Event]) -> Vec<Value> {
    events.iter().map(Event::to_json).collect()
}

fn names(events: &[Event]) -> Vec<String> {
    shown(events)
        .iter()
        .map(|value| value["event"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// 成り立たなかった条件の名前の一覧。
fn unmet(conditions: &[(&str, bool)]) -> Vec<String> {
    conditions
        .iter()
        .filter(|(_, held)| !held)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

fn listed_log(dir: &TestDir, query: LogQuery) -> Vec<Value> {
    shown(&log(&dir.records(), query).unwrap().events)
}

#[test]
fn 作成_検証_意味的な検証_記録の参照が_実物でつながる() {
    let dir = TestDir::new("read-flow");
    let hash = ContentHash::of(CONTENT.as_bytes());
    created(&dir);
    let first = validated(&dir).unwrap();
    let judgment = judged(&dir, hash.clone(), "20 文字以内").unwrap();
    let rows_after_judge = dir.judgment_rows();
    let second = validated(&dir).unwrap();
    validated(&dir).unwrap();
    let all = listed_log(
        &dir,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    );
    let detail = listed_log(&dir, LogQuery::ById(OperationId::new("judge:3").unwrap()));
    let summary: Vec<String> = all
        .iter()
        .map(|row| {
            format!(
                "{}:{}",
                row["command"].as_str().unwrap_or_default(),
                row["id"]
            )
        })
        .collect();
    let first_json = shown(&first);
    let second_json = shown(&second);
    let problems = unmet(&[
        (
            "最初の検証は validated と judgment_requested",
            names(&first) == ["validated", "judgment_requested"],
        ),
        (
            "最初の検証の未判定は 1 件",
            first_json[0]["counts"]["not-judged"] == 1,
        ),
        ("意味的な検証は judged", names(&judgment) == ["judged"]),
        (
            "意味的な検証で verified が 1 件",
            shown(&judgment)[0]["counts"]["verified"] == 1,
        ),
        (
            "次の検証は判定を引き継ぎ 未判定が無い",
            names(&second) == ["validated"]
                && second_json[0]["counts"]["verified"] == 1
                && second_json[0]["counts"]["not-judged"] == 0,
        ),
        (
            "ハッシュは文書の内容のハッシュ",
            second_json[0]["contentHash"] == hash.as_str(),
        ),
        (
            "記録の一覧は新しい順",
            summary
                == [
                    "validate:5",
                    "validate:4",
                    "validate:3",
                    "validate:2",
                    "create:1",
                ],
        ),
        (
            "1 件を指すと 参照した判定を返す",
            detail[0]["judgments"].as_array().is_some_and(|rows| {
                rows.len() == 1
                    && rows[0]["reason"] == "20 文字以内"
                    && rows[0]["instanceLocation"] == "/title"
            }),
        ),
        (
            "判定の行は意味的な検証で 1 件になり 検証を続けても増えない",
            rows_after_judge == 1 && dir.judgment_rows() == 1,
        ),
        (
            "1 件を指した判定の rule は rule の id",
            detail[0]["judgments"][0]["rule"] == "title-short",
        ),
        (
            "書いた文書は変わらない",
            dir.read("memo.json").as_deref() == Some(CONTENT),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 求めた組と合わない判定は_実物の記録にも保存されない() {
    let dir = TestDir::new("read-flow-mismatch");
    created(&dir);
    let stale = judged(&dir, ContentHash::of(b"{}"), "r").unwrap_err();
    let judgments = listed_log(
        &dir,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    );
    let problems = unmet(&[
        (
            "code が hash_mismatch",
            stale.code() == semantic_agent_schema_domain::ErrorCode::HashMismatch,
        ),
        (
            "操作の記録は作成の 1 件だけ",
            judgments.len() == 1 && judgments[0]["command"] == "create",
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 検索は_実物の文書と埋め込みのスキーマで通り_文書も記録も変えない() {
    let dir = TestDir::new("read-flow-search");
    created(&dir);
    let before = dir.records().list_operations(&[], &[], None).unwrap().len();
    let range = vec![path()];
    let prompt = search_requested(
        &dir.documents(),
        &dir.schemas(),
        &range,
        "定例の会議はどれか",
        &next_commands(),
    )
    .unwrap();
    let hash = ContentHash::of(CONTENT.as_bytes());
    let response = SearchResponse::parse(
        &json!({"matches": [{
            "path": "memo.json",
            "hash": hash.as_str(),
            "instanceLocation": "/title",
            "reason": "題名が定例",
        }]})
        .to_string(),
    )
    .unwrap();
    let by_question = receive_matches(&dir.documents(), &range, &response).unwrap();
    let by_condition = search_by_conditions(
        &dir.documents(),
        &range,
        &[SearchCondition {
            pointer: Pointer::new("/title").unwrap(),
            value: json!("定例会議"),
        }],
    )
    .unwrap();
    let problems = unmet(&[
        (
            "prompt の response は search-response のスキーマ",
            prompt.to_json()["prompt"]["response"]["$id"]
                == "urn:semantic-agent-schema:search-response:v2",
        ),
        (
            "問いで探した位置が返る",
            by_question.to_json()["matches"][0]["instanceLocation"] == "/title",
        ),
        (
            "条件で探した位置が返る",
            by_condition.to_json()["matches"][0]["instanceLocation"] == "/title",
        ),
        (
            "文書は変わらない",
            dir.read("memo.json").as_deref() == Some(CONTENT),
        ),
        (
            "記録は増えない",
            dir.records().list_operations(&[], &[], None).unwrap().len() == before,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}
