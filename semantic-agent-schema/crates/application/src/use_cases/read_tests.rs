//! 検証 ・ 意味的な検証 ・ 検索 ・ 記録の参照の試験。ポートの呼び出しの順でなく、返したイベントと、記録と文書の内容で確かめる。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use semantic_agent_schema_domain::{
    Change, ContentHash, ErrorCode, Failure, JudgedBy, Judgment, OperationId, OperationKind, Path,
    Pointer, Reason, ReceivedJudgment, Timestamp, Verdict, Violation, WriteIntent,
};
use serde_json::{Value, json};

use crate::ports::Records;
use crate::ports::testing::{
    CONCRETE_PATH, MEMO, World, concrete_file, concrete_title_pair, memo, memo_schema,
    title_target, unmet,
};
use crate::{
    Event, JudgmentResponse, LogQuery, NextCommands, SearchCondition, SearchResponse,
    SemanticValidateInput, ValidateInput, log, receive_matches, search_by_conditions,
    search_requested, semantic_validate, validate,
};

const TITLE: &str = "定例会議";

fn path() -> Path {
    Path::new("memo.json").unwrap()
}

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: crate::Surface::Cli,
    }
}

fn pointer(value: &str) -> Pointer {
    Pointer::new(value).unwrap()
}

/// 定例会議のメモが在る世界。
fn world_with_document() -> World {
    let mut world = World::new();
    world
        .documents
        .files
        .insert("memo.json".to_owned(), memo(TITLE));
    world
}

fn document_hash() -> ContentHash {
    ContentHash::of(&memo(TITLE))
}

fn run_validate(world: &mut World) -> Result<Vec<Event>, Failure> {
    validate(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.texts,
        &mut world.records,
        &world.clock,
        ValidateInput {
            path: path(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
}

/// 文書が従う Concrete のファイル（`schemas/memo.json`）を渡して検証する。
fn run_validate_with_concrete(world: &mut World) -> Result<Vec<Event>, Failure> {
    validate(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.texts,
        &mut world.records,
        &world.clock,
        ValidateInput {
            path: path(),
            concrete_path: Some(Path::new(CONCRETE_PATH).unwrap()),
            next_commands: next_commands(),
        },
    )
}

fn received_judgment(
    rule: &str,
    location: &str,
    verdict: Verdict,
    reason: &str,
) -> ReceivedJudgment {
    ReceivedJudgment {
        rule_id: rule.to_owned(),
        instance_location: pointer(location),
        verdict,
        reason: reason.to_owned(),
    }
}

fn title_received(verdict: Verdict, reason: &str) -> ReceivedJudgment {
    received_judgment("title-short", "/title", verdict, reason)
}

fn run_semantic_validate(
    world: &mut World,
    hash: ContentHash,
    received_judgments: Vec<ReceivedJudgment>,
) -> Result<Vec<Event>, Failure> {
    semantic_validate(
        &world.documents,
        &world.validator,
        &world.schemas,
        &mut world.records,
        &world.clock,
        SemanticValidateInput {
            path: path(),
            response: JudgmentResponse {
                content_hash: hash,
                judgments: received_judgments,
            },
            next_commands: next_commands(),
        },
    )
}

fn json_of(events: &[Event]) -> Vec<Value> {
    events.iter().map(Event::to_json).collect()
}

fn names(events: &[Event]) -> Vec<String> {
    json_of(events)
        .iter()
        .map(|value| value["event"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn title_violation() -> Violation {
    Violation::new(
        pointer("/title"),
        format!("{MEMO}#/properties/title/minLength"),
        "minLength: got 0, want 1".to_owned(),
    )
}

fn judgment(verdict: Verdict, reason: &str) -> Judgment {
    Judgment::new(title_target(&memo(TITLE)), verdict, JudgedBy::Ai, reason).unwrap()
}

// ---- 検証 ----

/// validated の判定の並びを、`verdict/by` の文字列で。
fn verdict_lines(events: &[Event]) -> Vec<String> {
    match events.first() {
        Some(Event::Validated(report)) => report
            .judgments()
            .map(|line| format!("{}/{}", line.verdict, line.by))
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn 検証に成功すると_検証が1件追記され_件数と判定を求める組がイベントで返り_文書は変わらない() {
    let mut world = world_with_document();
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let row = world.records.operations.first();
    let problems = unmet(&[
        (
            "イベントは validated と judgment_requested",
            names(&events) == ["validated", "judgment_requested"],
        ),
        (
            "validated が id ・ path ・ スキーマ ・ ハッシュを持つ",
            shown[0]["id"] == 1
                && shown[0]["path"] == "memo.json"
                && shown[0]["schemaId"] == MEMO
                && shown[0]["contentHash"] == document_hash().as_str(),
        ),
        (
            "件数は未判定が 1 件",
            shown[0]["counts"]
                == json!({"verified": 0, "violated": 0, "unverified": 0, "not-judged": 1}),
        ),
        (
            "validated の judgments は未判定の組を出さず空の配列",
            shown[0]["judgments"] == json!([]),
        ),
        (
            "未判定の組は judgment_requested の材料が rule と位置で持つ",
            {
                let request = crate::ports::testing::material(&shown[1]);
                request["rules"][0]["id"] == "title-short"
                    && request["rules"][0]["targets"][0]["location"] == "/title"
            },
        ),
        (
            "judgment_requested は event ・ counts ・ text だけを持ち_prompt ・ hash ・ path ・ next のキーが無い",
            shown[1].as_object().is_some_and(|object| {
                object.keys().map(String::as_str).collect::<Vec<_>>() == ["counts", "event", "text"]
            }),
        ),
        (
            "判定の依頼の材料が文書のハッシュを持ち_text に hash と next が入る",
            {
                let request = crate::ports::testing::material(&shown[1]);
                let text = shown[1]["text"].as_str().unwrap_or_default();
                request["content_hash"] == document_hash().as_str()
                    && text.contains(document_hash().as_str())
                    && request["next"]
                        .as_str()
                        .is_some_and(|next| !next.is_empty() && text.contains(next))
            },
        ),
        (
            "判定の依頼が続くので validated は next を持たず_instruction が続くイベントを指す",
            shown[0].get("next").is_none()
                && shown[0]["instruction"]
                    .as_str()
                    .is_some_and(|text| text.contains("続けて judgment_requested が出る")),
        ),
        (
            "判定の依頼の件数も同じ",
            shown[1]["counts"] == shown[0]["counts"],
        ),
        ("検証が 1 件追記される", world.records.operations.len() == 1),
        (
            "検証の種類 ・ path ・ ハッシュ",
            row.is_some_and(|r| {
                r.operation.id().as_str() == "validate:1"
                    && r.operation.kind() == OperationKind::Validate
                    && r.operation.path() == &path()
                    && r.operation.document_hash() == &document_hash()
            }),
        ),
        (
            "参照する判定は無い",
            row.is_some_and(|r| r.operation.judgments().is_empty()),
        ),
        (
            "文書は変わらない",
            world.documents.files.get("memo.json") == Some(&memo(TITLE)),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 同じ対象の判定が記録にあれば_検証はそれを参照し_判定を求める組は返らない() {
    let mut world = world_with_document();
    let stored = judgment(Verdict::Verified, "20 文字以内");
    world.records.judgments.push(stored.clone());
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let row = world.records.operations.first();
    let problems = unmet(&[
        ("イベントは validated だけ", names(&events) == ["validated"]),
        (
            "件数は verified が 1 件",
            shown[0]["counts"]
                == json!({"verified": 1, "violated": 0, "unverified": 0, "not-judged": 0}),
        ),
        (
            "判定の並びは記録の判定",
            shown[0]["judgments"][0]["verdict"] == "verified"
                && shown[0]["judgments"][0]["reason"] == "20 文字以内"
                && shown[0]["judgments"][0]["by"] == "ai",
        ),
        (
            "違反も未判定も無いので次にすることは無い",
            shown[0].get("next").is_none() && shown[0].get("instruction").is_none(),
        ),
        (
            "検証は判定の id を参照する",
            row.is_some_and(|r| r.operation.judgments() == [stored.id()]),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 文書の値が変わると_前の判定は数えず_判定を求める組になる() {
    let mut world = world_with_document();
    world.records.judgments.push(
        Judgment::new(
            title_target(&memo("以前の題名")),
            Verdict::Verified,
            JudgedBy::Ai,
            "以前の値への判定",
        )
        .unwrap(),
    );
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let problems = unmet(&[
        (
            "イベントは validated と judgment_requested",
            names(&events) == ["validated", "judgment_requested"],
        ),
        (
            "別の値への判定は数えない",
            shown[0]["counts"]
                == json!({"verified": 0, "violated": 0, "unverified": 0, "not-judged": 1}),
        ),
        (
            "検証は判定を参照しない",
            world
                .records
                .operations
                .first()
                .is_some_and(|r| r.operation.judgments().is_empty()),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 機械的な違反は失敗でなく結果で_違反の並びと件数と_update_の_next_を返す() {
    let mut world = world_with_document();
    world.validator.violations = vec![title_violation()];
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let problems = unmet(&[
        (
            "判定の 1 行目は機械の違反",
            shown[0]["judgments"][0]
                == json!({
                    "rule": format!("{MEMO}#/properties/title/minLength"),
                    "instanceLocation": "/title",
                    "verdict": "violated",
                    "by": "machine",
                    "reason": "minLength: got 0, want 1",
                }),
        ),
        (
            "件数は violated 1 と not-judged 1",
            shown[0]["counts"]
                == json!({"verified": 0, "violated": 1, "unverified": 0, "not-judged": 1}),
        ),
        (
            "次にすることは JSON Patch で直す update",
            shown[0]["next"].as_str().is_some_and(|next| {
                next.starts_with("semantic-agent-schema update memo.json")
                    && next.contains("--patch")
            }),
        ),
        (
            "検証が違反を持つ",
            world
                .records
                .operations
                .first()
                .is_some_and(|r| r.operation.violations() == [title_violation()]),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 文書が無ければ_file_not_found_で_記録に何も書かない() {
    let mut world = World::new();
    let failure = run_validate(&mut world).unwrap_err();
    let problems = unmet(&[
        (
            "code が file_not_found",
            failure.code() == ErrorCode::FileNotFound,
        ),
        ("次にすることが空でない", !failure.next_action().is_empty()),
        ("検証は追記されない", world.records.operations.is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 検証の判定の並びは_機械の違反_判定が在る組_判定が無い組の順に借りた行を出す() {
    let mut world = world_with_document();
    world.validator.violations = vec![title_violation()];
    world.validator.pairs = vec![
        crate::ports::testing::title_pair(),
        crate::ports::testing::title_pair(),
    ];
    let events = run_validate(&mut world).unwrap();
    assert_eq!(
        verdict_lines(&events),
        ["violated/machine", "not-judged/ai", "not-judged/ai"]
    );
}

#[test]
fn 同じ位置の組が重なっても_判定の依頼の位置は_rule_ごとに1度だけ_件数は組の数() {
    let mut world = world_with_document();
    world.validator.pairs = vec![
        crate::ports::testing::title_pair(),
        crate::ports::testing::title_pair(),
    ];
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let request = crate::ports::testing::material(&shown[1]);
    assert_eq!(
        (
            request["pair_count"].clone(),
            request["rules"][0]["targets"].as_array().map(Vec::len),
            request["rules"].as_array().map(Vec::len),
        ),
        (json!(2), Some(1), Some(1))
    );
}

// ---- 意味的な検証 ----

#[test]
fn 判定を受け取ると_対象つきで保存され_検証に参照が追記され_網羅の状況が返る() {
    let mut world = world_with_document();
    let events = run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "20 文字以内")],
    )
    .unwrap();
    let shown = json_of(&events);
    let stored = world
        .records
        .find_judgment(&title_target(&memo(TITLE)))
        .unwrap();
    let row = world.records.operations.first();
    let problems = unmet(&[
        ("イベントは judged だけ", names(&events) == ["judged"]),
        (
            "件数は verified が 1 件で未判定は無い",
            shown[0]["counts"]
                == json!({"verified": 1, "violated": 0, "unverified": 0, "not-judged": 0}),
        ),
        (
            "判定の並びは AI の判定",
            shown[0]["judgments"][0]["by"] == "ai"
                && shown[0]["judgments"][0]["rule"] == "title-short"
                && shown[0]["judgments"][0]["reason"] == "20 文字以内",
        ),
        (
            "違反が無いので次にすることは無い",
            shown[0].get("next").is_none() && shown[0].get("instruction").is_none(),
        ),
        (
            "判定が対象つきで保存される",
            stored
                .as_ref()
                .is_some_and(|j| j.reason() == "20 文字以内" && j.verdict() == Verdict::Verified),
        ),
        (
            "検証が判定を参照する",
            row.is_some_and(|r| {
                r.operation.id().as_str() == "judge:1"
                    && Some(r.operation.judgments().to_vec())
                        == stored.as_ref().map(|j| vec![j.id()])
            }),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 判定を受け取ったあとの検証は_その判定を参照し_判定を求める組を返さない() {
    let mut world = world_with_document();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "20 文字以内")],
    )
    .unwrap();
    let events = run_validate(&mut world).unwrap();
    let shown = json_of(&events);
    let problems = unmet(&[
        ("イベントは validated だけ", names(&events) == ["validated"]),
        (
            "件数は verified が 1 件",
            shown[0]["counts"]["verified"] == 1 && shown[0]["counts"]["not-judged"] == 0,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn ai_が_violated_と判定すると_更新の_prompt_の依頼を_next_に付ける() {
    let mut world = world_with_document();
    let events = run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Violated, "長すぎる")],
    )
    .unwrap();
    let shown = json_of(&events);
    let problems = unmet(&[
        ("violated が 1 件", shown[0]["counts"]["violated"] == 1),
        (
            "next は semantic update",
            shown[0]["next"] == "semantic-agent-schema semantic update memo.json --schemas schemas",
        ),
        (
            "instruction が終了コード 1 は violated を示しエラーでないことを伝える",
            shown[0]["instruction"].as_str().is_some_and(|text| {
                text.contains("終了コード 1 は、violated があることを示す。エラーではない")
            }),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 機械的な違反も_judged_の件数と判定の並びに数え_next_は_update() {
    let mut world = world_with_document();
    world.validator.violations = vec![title_violation()];
    let events = run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "20 文字以内")],
    )
    .unwrap();
    let shown = json_of(&events);
    let problems = unmet(&[
        (
            "件数は verified 1 と violated 1",
            shown[0]["counts"]["verified"] == 1 && shown[0]["counts"]["violated"] == 1,
        ),
        (
            "判定の並びは 2 行",
            shown[0]["judgments"].as_array().map(Vec::len) == Some(2),
        ),
        (
            "next は JSON Patch で直す update",
            shown[0]["next"]
                .as_str()
                .is_some_and(|next| next.contains("update memo.json") && next.contains("--patch")),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// 表の 1 行。説明 ・ response のハッシュ ・ 答え ・ 期待する code。
type Case = (&'static str, ContentHash, Vec<ReceivedJudgment>, ErrorCode);

/// 拒否されるべき response が、期待する code で拒否され、判定も検証も保存されていない、を外れた行の説明。
fn wrongly_handled(cases: &[Case]) -> Vec<&'static str> {
    cases
        .iter()
        .filter(|(_, hash, received_judgments, code)| {
            let mut world = world_with_document();
            let result =
                run_semantic_validate(&mut world, hash.clone(), received_judgments.clone());
            let rejected_as_expected = result.err().map(|failure| failure.code()) == Some(*code);
            let nothing_saved =
                world.records.judgments.is_empty() && world.records.operations.is_empty();
            !(rejected_as_expected && nothing_saved)
        })
        .map(|(name, _, _, _)| *name)
        .collect()
}

#[test]
fn いまの評価で特定できない組を含む判定は_保存されず_拒否される() {
    let ok = || title_received(Verdict::Verified, "20 文字以内");
    let cases: Vec<Case> = vec![
        (
            "prompt に無い rule",
            document_hash(),
            vec![
                ok(),
                received_judgment("zz", "/title", Verdict::Verified, "r"),
            ],
            ErrorCode::ResponseMismatch,
        ),
        (
            "prompt に無い位置",
            document_hash(),
            vec![
                ok(),
                received_judgment("title-short", "/other", Verdict::Verified, "r"),
            ],
            ErrorCode::ResponseMismatch,
        ),
        (
            "同じ組に 2 回答える",
            document_hash(),
            vec![ok(), ok()],
            ErrorCode::ResponseMismatch,
        ),
        (
            "理由が空",
            document_hash(),
            vec![title_received(Verdict::Verified, "")],
            ErrorCode::ResponseMismatch,
        ),
        (
            "ハッシュが違う",
            ContentHash::of(b"{}"),
            vec![ok()],
            ErrorCode::HashMismatch,
        ),
    ];
    assert_eq!(wrongly_handled(&cases), Vec::<&str>::new());
}

#[test]
fn 判定の_response_を_json_の文字列から読む() {
    let text = format!(
        r#"{{"contentHash": "{}", "judgments": [{{"rule": "title-short", "instanceLocation": "/title", "verdict": "verified", "reason": "r"}}]}}"#,
        document_hash()
    );
    let parsed = JudgmentResponse::parse(&text).unwrap();
    assert_eq!(
        parsed,
        JudgmentResponse {
            content_hash: document_hash(),
            judgments: vec![title_received(Verdict::Verified, "r")],
        }
    );
}

/// 読めない response の説明と、その code が違うものの一覧。
fn unreadable_responses_with_wrong_code() -> Vec<&'static str> {
    let cases = [
        ("JSON でない", "{", ErrorCode::InvalidJson),
        (
            "contentHash が無い",
            r#"{"judgments": []}"#,
            ErrorCode::ResponseMismatch,
        ),
        (
            "verdict が表に無い",
            r#"{"contentHash": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "judgments": [{"rule": "r", "instanceLocation": "", "verdict": "ok", "reason": "r"}]}"#,
            ErrorCode::ResponseMismatch,
        ),
    ];
    cases
        .iter()
        .filter(|(_, text, code)| {
            JudgmentResponse::parse(text)
                .err()
                .map(|failure| failure.code())
                != Some(*code)
        })
        .map(|(name, _, _)| *name)
        .collect()
}

#[test]
fn 読めない判定の_response_は_invalid_json_か_response_mismatch() {
    assert_eq!(unreadable_responses_with_wrong_code(), Vec::<&str>::new());
}

// ---- 検索 ----

fn plan(title: &str, tags: &[&str]) -> Vec<u8> {
    json!({"$schema": "urn:example:plan:v1", "title": title, "tags": tags})
        .to_string()
        .into_bytes()
}

fn world_with_plans() -> World {
    let mut world = World::new();
    let files = &mut world.documents.files;
    files.insert("a.json".to_owned(), plan("春の計画", &["花見"]));
    files.insert("b.json".to_owned(), plan("夏の計画", &[]));
    files.insert(
        "c.json".to_owned(),
        json!({"title": "春の計画"}).to_string().into_bytes(),
    );
    world
}

fn range(names: &[&str]) -> Vec<Path> {
    names.iter().map(|name| Path::new(name).unwrap()).collect()
}

fn hash_of(world: &World, name: &str) -> String {
    ContentHash::of(&world.documents.files[name])
        .as_str()
        .to_owned()
}

fn condition(location: &str, value: Value) -> SearchCondition {
    SearchCondition {
        pointer: pointer(location),
        value,
    }
}

#[test]
fn 問いで探す_prompt_は_範囲の_path_とハッシュだけを渡す() {
    let world = world_with_plans();
    let event = search_requested(
        &world.documents,
        &world.schemas,
        &range(&["a.json", "b.json"]),
        "花見の計画はどれか",
        &next_commands(),
    )
    .unwrap();
    let shown = event.to_json();
    let problems = unmet(&[
        (
            "event が search_requested",
            shown["event"] == "search_requested",
        ),
        (
            "問いを持つ",
            shown["prompt"]["question"] == "花見の計画はどれか",
        ),
        (
            "範囲の path とハッシュだけを持つ",
            shown["prompt"]["documents"]
                == json!([
                    {"path": "a.json", "hash": hash_of(&world, "a.json")},
                    {"path": "b.json", "hash": hash_of(&world, "b.json")},
                ]),
        ),
        (
            "next は matches を渡す search",
            shown["prompt"]["next"]
                == "semantic-agent-schema search a.json b.json --matches '<response の形に従う JSON>'",
        ),
        (
            "response は search-response のスキーマ",
            shown["prompt"]["response"]["$id"] == "urn:semantic-agent-schema:search-response:v2",
        ),
        (
            "文書の内容は貼らない",
            !shown.to_string().contains("春の計画"),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 検索の依頼は_文書が無ければ_file_not_found_問いが空なら_arguments_invalid() {
    let world = world_with_plans();
    let missing = search_requested(
        &world.documents,
        &world.schemas,
        &range(&["x.json"]),
        "問い",
        &next_commands(),
    )
    .unwrap_err();
    let empty = search_requested(
        &world.documents,
        &world.schemas,
        &range(&["a.json"]),
        "",
        &next_commands(),
    )
    .unwrap_err();
    assert_eq!(
        (missing.code(), empty.code()),
        (ErrorCode::FileNotFound, ErrorCode::ArgumentsInvalid)
    );
}

#[test]
fn 条件で探すと_すべての条件を満たす文書の条件ごとの位置を返し_範囲の外は探さない() {
    let world = world_with_plans();
    let both = search_by_conditions(
        &world.documents,
        &range(&["a.json", "b.json"]),
        &[
            condition("/title", json!("春の計画")),
            condition("/tags/0", json!("花見")),
        ],
    )
    .unwrap()
    .to_json();
    let one = search_by_conditions(
        &world.documents,
        &range(&["a.json", "b.json"]),
        &[condition("/title", json!("春の計画"))],
    )
    .unwrap()
    .to_json();
    let outside = search_by_conditions(
        &world.documents,
        &range(&["b.json"]),
        &[condition("/title", json!("春の計画"))],
    )
    .unwrap()
    .to_json();
    let partial = search_by_conditions(
        &world.documents,
        &range(&["a.json"]),
        &[
            condition("/title", json!("春の計画")),
            condition("/tags/0", json!("紅葉")),
        ],
    )
    .unwrap()
    .to_json();
    let hash = hash_of(&world, "a.json");
    let problems = unmet(&[
        ("範囲を返す", both["range"] == json!(["a.json", "b.json"])),
        (
            "2 条件を満たせば 2 つの位置",
            both["matches"]
                == json!([
                    {"path": "a.json", "hash": hash, "instanceLocation": "/title"},
                    {"path": "a.json", "hash": hash, "instanceLocation": "/tags/0"},
                ]),
        ),
        (
            "1 条件でも探せる",
            one["matches"]
                == json!([{"path": "a.json", "hash": hash, "instanceLocation": "/title"}]),
        ),
        ("範囲の外の文書は探さない", outside["matches"] == json!([])),
        (
            "1 つでも満たさなければ返さない",
            partial["matches"] == json!([]),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

fn matched(world: &World, location: &str, reason: &str) -> SearchResponse {
    SearchResponse::parse(
        &json!({"matches": [{
            "path": "a.json",
            "hash": hash_of(world, "a.json"),
            "instanceLocation": location,
            "reason": reason,
        }]})
        .to_string(),
    )
    .unwrap()
}

#[test]
fn matches_を受け取ると_出どころを確かめて_理由つきで_found_を返す() {
    let world = world_with_plans();
    let event = receive_matches(
        &world.documents,
        &range(&["a.json", "b.json"]),
        &matched(&world, "/tags/0", "春の行事だから"),
    )
    .unwrap();
    let shown = event.to_json();
    let problems = unmet(&[
        ("範囲を返す", shown["range"] == json!(["a.json", "b.json"])),
        (
            "理由つきの位置を返す",
            shown["matches"]
                == json!([{
                    "path": "a.json",
                    "hash": hash_of(&world, "a.json"),
                    "instanceLocation": "/tags/0",
                    "reason": "春の行事だから",
                }]),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn matches_が空なら_found_の_matches_も空() {
    let world = world_with_plans();
    let event = receive_matches(
        &world.documents,
        &range(&["a.json"]),
        &SearchResponse::parse(r#"{"matches": []}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(event.to_json()["matches"], json!([]));
}

/// 表の 1 行。説明 ・ 範囲 ・ response ・ 期待する code。
type MatchCase = (&'static str, Vec<Path>, SearchResponse, ErrorCode);

fn wrongly_accepted(cases: &[MatchCase], world: &World) -> Vec<&'static str> {
    cases
        .iter()
        .filter(|(_, paths, response, code)| {
            receive_matches(&world.documents, paths, response)
                .err()
                .map(|failure| failure.code())
                != Some(*code)
        })
        .map(|(name, _, _, _)| *name)
        .collect()
}

#[test]
fn 出どころが合わない_matches_は_拒否する() {
    let world = world_with_plans();
    let outside = SearchResponse::parse(
        &json!({"matches": [{
            "path": "c.json",
            "hash": hash_of(&world, "c.json"),
            "instanceLocation": "/title",
            "reason": "春の行事だから",
        }]})
        .to_string(),
    )
    .unwrap();
    let stale = SearchResponse::parse(
        &json!({"matches": [{
            "path": "a.json",
            "hash": ContentHash::of(b"{}").as_str(),
            "instanceLocation": "/title",
            "reason": "春の行事だから",
        }]})
        .to_string(),
    )
    .unwrap();
    let cases: Vec<MatchCase> = vec![
        (
            "範囲の外の path",
            range(&["a.json"]),
            outside,
            ErrorCode::ResponseMismatch,
        ),
        (
            "ハッシュがいまと違う",
            range(&["a.json"]),
            stale,
            ErrorCode::HashMismatch,
        ),
        (
            "文書に無い instance location",
            range(&["a.json"]),
            matched(&world, "/nothing", "春の行事だから"),
            ErrorCode::ResponseMismatch,
        ),
        (
            "理由が空",
            range(&["a.json"]),
            matched(&world, "/title", ""),
            ErrorCode::ResponseMismatch,
        ),
    ];
    assert_eq!(wrongly_accepted(&cases, &world), Vec::<&str>::new());
}

#[test]
fn 検索は_文書も記録も変えない() {
    let world = world_with_plans();
    let before = world.documents.files.clone();
    search_by_conditions(
        &world.documents,
        &range(&["a.json"]),
        &[condition("/title", json!("春の計画"))],
    )
    .unwrap();
    receive_matches(
        &world.documents,
        &range(&["a.json"]),
        &matched(&world, "/title", "理由"),
    )
    .unwrap();
    let problems = unmet(&[
        ("文書は変わらない", world.documents.files == before),
        ("一時ファイルも無い", world.documents.temporaries.is_empty()),
        (
            "記録は空",
            world.records.order.is_empty() && world.records.judgments.is_empty(),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- 記録の参照 ----

fn update_intent(sequence: u64) -> WriteIntent {
    WriteIntent {
        id: OperationId::new(&format!("update:{sequence}")).unwrap(),
        kind: OperationKind::Update,
        path: path(),
        schema_id: MEMO.to_owned(),
        concrete_hash: ContentHash::of(b"concrete"),
        content_hash: ContentHash::of(b"after"),
        changes: vec![Change::replace(
            pointer("/title"),
            "\"定例会議\"".to_owned(),
            "\"週次会議\"".to_owned(),
            Reason::new("題名を週次にする"),
        )],
    }
}

/// 更新 1 件と、検証 1 件と、意味的な検証 1 件がこの順に記録された世界。
fn world_with_history() -> World {
    let mut world = world_with_document();
    let intent = update_intent(1);
    world
        .records
        .write_intent(&intent, Timestamp(1_700_000_000))
        .unwrap();
    world
        .records
        .write_confirmation(&intent.id, Timestamp(1_700_000_001))
        .unwrap();
    run_validate(&mut world).unwrap();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "一回目の判定")],
    )
    .unwrap();
    world
}

fn run_log(world: &World, query: LogQuery) -> Result<crate::LogResult, Failure> {
    log(&world.records, query)
}

fn listed(world: &World, query: LogQuery) -> Vec<Value> {
    json_of(&run_log(world, query).unwrap().events)
}

#[test]
fn 一覧は_操作を新しい順に_コマンドと通し番号と_path_と時刻つきで返す() {
    let world = world_with_history();
    let rows = listed(
        &world,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    );
    let summary: Vec<String> = rows
        .iter()
        .map(|row| {
            format!(
                "{}:{}",
                row["command"].as_str().unwrap_or_default(),
                row["id"]
            )
        })
        .collect();
    let problems = unmet(&[
        (
            "新しい順",
            summary == ["validate:2", "validate:1", "update:1"],
        ),
        (
            "listed の欄",
            rows[0]["event"] == "listed"
                && rows[0]["path"] == "memo.json"
                && rows[0]["at"] == "2023-11-14T22:13:20Z"
                && rows[0]["contentHash"] == document_hash().as_str(),
        ),
        (
            "検証の種類",
            rows[0]["validation"] == "judged" && rows[1]["validation"] == "validated",
        ),
        (
            "書く操作に検証の種類は無い",
            rows[2].get("validation").is_none(),
        ),
        (
            "一覧は変更も判定も持たない",
            rows.iter()
                .all(|row| row.get("changes").is_none() && row.get("judgments").is_none()),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 一覧が返す検証の番号は_command_を_validate_にして_意味的な検証も引ける() {
    let world = world_with_history();
    let judged = listed(
        &world,
        LogQuery::ById(OperationId::new("validate:2").unwrap()),
    );
    let problems = unmet(&[
        ("1 件が返る", judged.len() == 1),
        ("判定の記録である", judged[0]["validation"] == "judged"),
        ("従うスキーマの $id を持つ", judged[0]["schemaId"] == MEMO),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 一覧は_schema_id_を持たず_1_件を指したときだけ持つ() {
    let world = world_with_history();
    let rows = listed(
        &world,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    );
    assert!(rows.iter().all(|row| row.get("schemaId").is_none()));
}

#[test]
fn 一覧は_件数と_path_で絞れる() {
    let mut world = world_with_history();
    world
        .documents
        .files
        .insert("other.json".to_owned(), memo("別"));
    let two = listed(
        &world,
        LogQuery::List {
            paths: Vec::new(),
            limit: Some(2),
        },
    );
    let filtered = listed(
        &world,
        LogQuery::List {
            paths: range(&["other.json"]),
            limit: None,
        },
    );
    let by_path = listed(
        &world,
        LogQuery::List {
            paths: range(&["memo.json"]),
            limit: Some(1),
        },
    );
    let problems = unmet(&[
        ("件数で絞る", two.len() == 2 && two[0]["id"] == 2),
        ("記録に無い path は空", filtered.is_empty()),
        (
            "path と件数を合わせて絞る",
            by_path.len() == 1 && by_path[0]["id"] == 2,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 書く操作を指すと_変更を位置ごとに返す() {
    let world = world_with_history();
    let rows = listed(
        &world,
        LogQuery::ById(OperationId::new("update:1").unwrap()),
    );
    assert_eq!(
        rows[0]["changes"],
        json!([{"instanceLocation": "/title", "op": "replace", "before": "\"定例会議\"", "after": "\"週次会議\""}])
    );
}

#[test]
fn 検証を指すと_その操作が参照した判定を返す() {
    let world = world_with_history();
    let rows = listed(&world, LogQuery::ById(OperationId::new("judge:2").unwrap()));
    let problems = unmet(&[
        ("検証の種類は judged", rows[0]["validation"] == "judged"),
        (
            "判定は 1 件で 理由と位置を持つ",
            rows[0]["judgments"].as_array().is_some_and(|judgments| {
                judgments.len() == 1
                    && judgments[0]["reason"] == "一回目の判定"
                    && judgments[0]["instanceLocation"] == "/title"
                    && judgments[0]["by"] == "ai"
                    && judgments[0]["verdict"] == "verified"
                    && judgments[0]["rule"] == "title-short"
            }),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 判定は参照で返し_後から同じ対象の判定が追記されても_過去の操作の判定は変わらない() {
    let mut world = world_with_history();
    world
        .records
        .judgments
        .push(judgment(Verdict::Violated, "二回目の判定"));
    let latest = world
        .records
        .find_judgment(&title_target(&memo(TITLE)))
        .unwrap()
        .map(|j| j.reason().to_owned());
    let rows = listed(&world, LogQuery::ById(OperationId::new("judge:2").unwrap()));
    let problems = unmet(&[
        (
            "対象で引くと最新の判定",
            latest.as_deref() == Some("二回目の判定"),
        ),
        (
            "操作が参照した判定は一回目のまま",
            rows[0]["judgments"][0]["reason"] == "一回目の判定",
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 記録に無い操作を指すと_operation_not_found() {
    let world = world_with_history();
    let failure = run_log(
        &world,
        LogQuery::ById(OperationId::new("create:9").unwrap()),
    )
    .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::OperationNotFound);
}

#[test]
fn 記録が空なら_一覧も確定のない意図も空() {
    let world = World::new();
    let output = run_log(
        &world,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    )
    .unwrap();
    assert_eq!((output.events.len(), output.unconfirmed.len()), (0, 0));
}

#[test]
fn 確定のない意図は_write_unconfirmed_として一緒に報告し_記録は変えない() {
    let mut world = world_with_history();
    world
        .records
        .write_intent(&update_intent(2), Timestamp(1_700_000_100))
        .unwrap();
    let before = world.records.order.len();
    let output = run_log(
        &world,
        LogQuery::List {
            paths: Vec::new(),
            limit: None,
        },
    )
    .unwrap();
    let codes: Vec<ErrorCode> = output.unconfirmed.iter().map(Failure::code).collect();
    let problems = unmet(&[
        (
            "write_unconfirmed が 1 件",
            codes == [ErrorCode::WriteUnconfirmed],
        ),
        ("一覧には未確定の操作も在る", output.events.len() == before),
        ("記録は変わらない", world.records.order.len() == before),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 検証を続けても_判定の行は増えず_判定を受け取ったときだけ増える() {
    let mut world = world_with_document();
    let at_start = world.records.judgments.len();
    run_validate(&mut world).unwrap();
    let after_validate = world.records.judgments.len();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "20 文字以内")],
    )
    .unwrap();
    let after_judge = world.records.judgments.len();
    run_validate(&mut world).unwrap();
    run_validate(&mut world).unwrap();
    let after_validates = world.records.judgments.len();
    assert_eq!(
        (at_start, after_validate, after_judge, after_validates),
        (0, 0, 1, 1)
    );
}

// ---- 判定を受け取る（特定できる組 ・ 判定済みの組） ----

#[test]
fn 判定済みの組にも判定を追記でき_後の判定を使う() {
    let mut world = world_with_document();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "20 文字以内")],
    )
    .unwrap();
    let events = run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Violated, "いいえ。長い")],
    )
    .unwrap();
    let shown = json_of(&events);
    assert_eq!(
        (
            shown[0]["counts"].clone(),
            shown[0]["judgments"][0]["reason"].clone()
        ),
        (
            json!({"verified": 0, "violated": 1, "unverified": 0, "not-judged": 0}),
            json!("いいえ。長い")
        )
    );
}

#[test]
fn 判定し直した後の検証は_後の判定を数える() {
    let mut world = world_with_document();
    for (verdict, reason) in [(Verdict::Verified, "はい"), (Verdict::Violated, "いいえ")] {
        run_semantic_validate(
            &mut world,
            document_hash(),
            vec![title_received(verdict, reason)],
        )
        .unwrap();
    }
    let shown = json_of(&run_validate(&mut world).unwrap());
    assert_eq!(shown[0]["counts"]["violated"], 1);
}

#[test]
fn 答えの無い判定を受け取ると_判定を受け取っていない変更点の組を_操作が持つ() {
    let mut world = world_with_document();
    run_semantic_validate(&mut world, document_hash(), vec![]).unwrap();
    let unjudged: Vec<String> = world.records.operations[0]
        .operation
        .unjudged_pairs()
        .iter()
        .map(|pair| pair.rule_id().to_owned())
        .collect();
    assert_eq!(unjudged, ["title-short"]);
}

#[test]
fn 判定を受け取っていない組は_次の検証でも判定の依頼に残る() {
    let mut world = world_with_document();
    run_semantic_validate(&mut world, document_hash(), vec![]).unwrap();
    assert_eq!(
        names(&run_validate(&mut world).unwrap()),
        ["validated", "judgment_requested"]
    );
}

// ---- 変更点の基準 ----

#[test]
fn 検証は変更点の基準を動かさない() {
    let mut world = world_with_document();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "はい")],
    )
    .unwrap();
    run_validate(&mut world).unwrap();
    let baseline = world.records.last_judged(&path()).unwrap().unwrap();
    assert_eq!(baseline.operation.id.as_str(), "judge:1");
}

#[test]
fn 判定し直しも_judge_として記録され_次の基準になる() {
    let mut world = world_with_document();
    for reason in ["はい", "もう一度はい"] {
        run_semantic_validate(
            &mut world,
            document_hash(),
            vec![title_received(Verdict::Verified, reason)],
        )
        .unwrap();
    }
    let baseline = world.records.last_judged(&path()).unwrap().unwrap();
    assert_eq!(baseline.operation.id.as_str(), "judge:2");
}

#[test]
fn 基準の内容は_判定した時点の内容になる() {
    let mut world = world_with_document();
    run_semantic_validate(&mut world, document_hash(), vec![]).unwrap();
    let baseline = world.records.last_judged(&path()).unwrap().unwrap();
    assert_eq!(baseline.content, memo(TITLE));
}

#[test]
fn 判定したことが無ければ_基準は無い() {
    let mut world = world_with_document();
    run_validate(&mut world).unwrap();
    assert_eq!(world.records.last_judged(&path()).unwrap(), None);
}

// ---- 判定の依頼の順（Concrete を先に） ----

/// Concrete のファイルが在り、Concrete の題名に判定する組がある世界。
fn world_with_concrete() -> World {
    let mut world = world_with_document();
    world
        .documents
        .files
        .insert(CONCRETE_PATH.to_owned(), concrete_file("メモ"));
    world.validator.concrete_pairs = vec![concrete_title_pair()];
    world
}

fn concrete_path() -> Path {
    Path::new(CONCRETE_PATH).unwrap()
}

/// Concrete の判定を、受け取って記録する。
fn judge_concrete(world: &mut World) {
    let hash = ContentHash::of(&concrete_file("メモ"));
    semantic_validate(
        &world.documents,
        &world.validator,
        &world.schemas,
        &mut world.records,
        &world.clock,
        SemanticValidateInput {
            path: concrete_path(),
            response: JudgmentResponse {
                content_hash: hash,
                judgments: vec![received_judgment(
                    "concrete-title",
                    "/title",
                    Verdict::Verified,
                    "はい",
                )],
            },
            next_commands: next_commands(),
        },
    )
    .unwrap();
}

fn requested_path(events: &[Event]) -> Option<String> {
    json_of(events)
        .iter()
        .find(|shown| shown["event"] == "judgment_requested")
        .and_then(|shown| {
            crate::ports::testing::material(shown)["path"]
                .as_str()
                .map(str::to_owned)
        })
}

#[test]
fn concrete_に判定の無い組があり_文書に判定する組があれば_concrete_の依頼を先に返す() {
    let mut world = world_with_concrete();
    let events = run_validate_with_concrete(&mut world).unwrap();
    assert_eq!(requested_path(&events).as_deref(), Some(CONCRETE_PATH));
}

#[test]
fn concrete_の依頼が先のとき_検証の_instruction_は_concrete_を先に判定すると伝える() {
    let mut world = world_with_concrete();
    let shown = json_of(&run_validate_with_concrete(&mut world).unwrap());
    assert!(shown[0]["instruction"].as_str().is_some_and(|text| {
        text.contains("先に、Concrete schemas/memo.json の判定していない組を判定する")
    }));
}

#[test]
fn concrete_の判定が済んでいれば_文書の依頼を返す() {
    let mut world = world_with_concrete();
    judge_concrete(&mut world);
    let events = run_validate_with_concrete(&mut world).unwrap();
    assert_eq!(requested_path(&events).as_deref(), Some("memo.json"));
}

#[test]
fn concrete_に判定の無い組があっても_文書に判定する組が無ければ_依頼を返さない() {
    let mut world = world_with_concrete();
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "はい")],
    )
    .unwrap();
    let events = run_validate_with_concrete(&mut world).unwrap();
    assert_eq!(names(&events), ["validated"]);
}

#[test]
fn concrete_も文書も判定が済んでいれば_依頼を返さない() {
    let mut world = world_with_concrete();
    judge_concrete(&mut world);
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "はい")],
    )
    .unwrap();
    let events = run_validate_with_concrete(&mut world).unwrap();
    assert_eq!(names(&events), ["validated"]);
}

#[test]
fn concrete_のファイルを渡さなければ_concrete_の判定は先に求めない() {
    let mut world = world_with_concrete();
    let events = run_validate(&mut world).unwrap();
    assert_eq!(requested_path(&events).as_deref(), Some("memo.json"));
}

// ---- Concrete が変わった操作 ----

/// 判定した後に具体スキーマが変わり、Concrete のファイルを `operation` の操作で変えた、と記録した世界。
fn world_after_concrete_change(operation: Option<&str>) -> World {
    let mut world = world_with_concrete();
    judge_concrete(&mut world);
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Verified, "はい")],
    )
    .unwrap();
    let mut changed = memo_schema();
    changed["x-prompt"]["meaning"] = json!("メモ 1 件（直した）");
    world
        .schemas
        .schemas
        .insert(MEMO.to_owned(), changed.to_string());
    if let Some(operation) = operation {
        let id = OperationId::new(operation).unwrap();
        world
            .records
            .write_intent(
                &WriteIntent {
                    id: id.clone(),
                    kind: OperationKind::Update,
                    path: concrete_path(),
                    schema_id: semantic_agent_schema_domain::ids::ABSTRACT.to_owned(),
                    concrete_hash: ContentHash::of(b"abstract"),
                    content_hash: ContentHash::of(&concrete_file("メモ")),
                    changes: vec![],
                },
                Timestamp(1),
            )
            .unwrap();
        world.records.write_confirmation(&id, Timestamp(2)).unwrap();
    }
    world
}

#[test]
fn concrete_のハッシュが前回の判定のあとに変わると_変えた操作の番号を_instruction_に書く() {
    let mut world = world_after_concrete_change(Some("update:7"));
    let shown = json_of(&run_validate_with_concrete(&mut world).unwrap());
    assert!(
        shown[0]["instruction"]
            .as_str()
            .is_some_and(|text| text.contains("Concrete schemas/memo.json が update:7 の操作で変わったので、すべての位置を判定し直す"))
    );
}

#[test]
fn 変えた操作が記録に無ければ_記録に無いと_instruction_に書く() {
    let mut world = world_after_concrete_change(None);
    let shown = json_of(&run_validate_with_concrete(&mut world).unwrap());
    assert!(
        shown[0]["instruction"]
            .as_str()
            .is_some_and(|text| text.contains("変えた操作は記録に無い"))
    );
}

#[test]
fn concrete_が変わっていなければ_instruction_に変えた操作を書かない() {
    let mut world = world_with_concrete();
    judge_concrete(&mut world);
    let shown = json_of(&run_validate_with_concrete(&mut world).unwrap());
    assert!(
        shown[0]["instruction"]
            .as_str()
            .is_some_and(|text| !text.contains("変わった"))
    );
}

#[test]
fn concrete_が変わると_文書のすべての組を判定し直す依頼を返す() {
    let mut world = world_after_concrete_change(Some("update:7"));
    let events = run_validate_with_concrete(&mut world).unwrap();
    let shown = json_of(&events);
    assert_eq!(crate::ports::testing::material(&shown[1])["pair_count"], 1);
}

// ---- x-prompt の改善 ----

fn run_improve(world: &World) -> Result<Event, Failure> {
    crate::improve(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.texts,
        &world.records,
        &crate::ImproveInput {
            schema_id: MEMO.to_owned(),
            concrete_path: concrete_path(),
            next_commands: next_commands(),
        },
    )
}

/// Concrete を判定済みにし、文書の題名を `verdict` と判定して記録した世界。
fn world_with_title_judged(verdict: Verdict) -> World {
    let mut world = world_with_concrete();
    judge_concrete(&mut world);
    run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(verdict, "題名が何を指すか決められない")],
    )
    .unwrap();
    world
}

fn operation_count(world: &World) -> usize {
    world.records.list_operations(&[], &[], None).unwrap().len()
}

#[test]
fn 改善は_従う文書の_unverified_を_rule_を持つ位置にまとめ_いまの値と理由を添えた依頼を返す() {
    let world = world_with_title_judged(Verdict::Unverified);
    let shown = run_improve(&world).unwrap().to_json();
    let material = crate::ports::testing::material(&shown);
    let position = &material["positions"][0];
    assert_eq!(
        (
            shown["event"].clone(),
            position["keyword_location"].clone(),
            position["unverified"][0]["document"].clone(),
            position["unverified"][0]["value"].clone(),
            position["unverified"][0]["reason"].clone(),
            position["rules"][0]["id"].clone(),
        ),
        (
            json!("improvement_requested"),
            json!("#/properties/title"),
            json!("memo.json"),
            json!("\"定例会議\""),
            json!("題名が何を指すか決められない"),
            json!("title-short"),
        )
    );
}

#[test]
fn 改善の依頼の_next_は_concrete_の更新() {
    let world = world_with_title_judged(Verdict::Unverified);
    let shown = run_improve(&world).unwrap().to_json();
    assert_eq!(
        crate::ports::testing::material(&shown)["next"],
        json!(
            "semantic-agent-schema update schemas/memo.json --schemas schemas --patch '<response の形に従う JSON Patch>'"
        )
    );
}

#[test]
fn 集まるものが無ければ_依頼を返さず_改善するものが無いと示す() {
    let world = world_with_title_judged(Verdict::Verified);
    let shown = run_improve(&world).unwrap().to_json();
    assert_eq!(
        (shown["event"].clone(), shown.get("next").is_none()),
        (json!("nothing_to_improve"), true)
    );
}

#[test]
fn 判定が何も無い_concrete_は_先に_concrete_の判定の依頼を返す() {
    let world = world_with_concrete();
    assert_eq!(
        run_improve(&world).unwrap().to_json()["event"],
        "judgment_requested"
    );
}

#[test]
fn 記録にある文書がいまは無ければ_集めず_instruction_に書く() {
    let mut world = world_with_title_judged(Verdict::Unverified);
    world.documents.files.remove("memo.json");
    let shown = run_improve(&world).unwrap().to_json();
    assert_eq!(shown["event"], "nothing_to_improve");
    assert!(
        shown["instruction"]
            .as_str()
            .is_some_and(|text| text.contains("memo.json（文書がいまは無い）")),
        "{shown}"
    );
}

#[test]
fn 文書が別の_concrete_に従うように変わっていれば_集めずその_id_を書く() {
    let mut world = world_with_title_judged(Verdict::Unverified);
    world.documents.files.insert(
        "memo.json".to_owned(),
        json!({"$schema": "urn:example:other:v1", "title": "定例会議"})
            .to_string()
            .into_bytes(),
    );
    let shown = run_improve(&world).unwrap().to_json();
    assert!(
        shown["instruction"]
            .as_str()
            .is_some_and(|text| text.contains("別の Concrete（`urn:example:other:v1`）に従う")),
        "{shown}"
    );
}

#[test]
fn 判定した位置が文書のいまの内容に無ければ_集めず_移ったと書く() {
    let mut world = world_with_title_judged(Verdict::Unverified);
    world.documents.files.insert(
        "memo.json".to_owned(),
        json!({"$schema": MEMO, "heading": "定例会議"})
            .to_string()
            .into_bytes(),
    );
    let shown = run_improve(&world).unwrap().to_json();
    assert!(
        shown["instruction"]
            .as_str()
            .is_some_and(|text| text.contains("判定した位置が、文書のいまの内容に無い（移った）")),
        "{shown}"
    );
}

#[test]
fn 改善は_文書も記録も変えない() {
    let world = world_with_title_judged(Verdict::Unverified);
    let before = (operation_count(&world), world.documents.files.clone());
    run_improve(&world).unwrap();
    assert_eq!(
        before,
        (operation_count(&world), world.documents.files.clone())
    );
}

#[test]
fn concrete_のファイルが無ければ_file_not_found() {
    let world = world_with_document();
    assert_eq!(
        run_improve(&world).unwrap_err().code(),
        ErrorCode::FileNotFound
    );
}

#[test]
fn 判定に_unverified_があれば_止めずに記録し_improve_を案内する_next_は付けない() {
    let mut world = world_with_document();
    let events = run_semantic_validate(
        &mut world,
        document_hash(),
        vec![title_received(Verdict::Unverified, "決められない")],
    )
    .unwrap();
    let shown = json_of(&events);
    assert_eq!(
        (
            shown[0]["instruction"].clone(),
            shown[0].get("next").is_none(),
            operation_count(&world)
        ),
        (
            json!(
                "判定できなかった組を記録した。x-prompt の改善は、依頼があったときに improve で集める"
            ),
            true,
            1
        )
    );
}
