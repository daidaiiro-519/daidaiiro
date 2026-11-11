//! 書く操作（作成 ・ 更新）の試験。ポートの呼び出しの順でなく、返したイベントと、記録と文書の内容で確かめる。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use semantic_agent_schema_domain::{
    Change, ChangeOp, ContentHash, ErrorCode, Failure, JudgedBy, Judgment, OperationId, Path,
    Pointer, Reason, Timestamp, Verdict,
};

use crate::ports::testing::{
    MEMO, RacingDocuments, Stage, World, material, memo, title_target, unmet,
};
use crate::ports::{Patched, Records};
use crate::{
    CreateInput, Event, NextCommands, UpdateInput, create, describe, generation_requested,
    unconfirmed_intent_failures, update, update_requested,
};

fn path() -> Path {
    Path::new("memo.json").unwrap()
}

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: crate::Surface::Cli,
    }
}

fn create_input(content: Vec<u8>) -> CreateInput {
    CreateInput {
        path: path(),
        content,
        reason: Reason::new("メモを作る"),
        concrete_path: None,
        next_commands: next_commands(),
    }
}

fn run_create(world: &mut World, input: CreateInput) -> Result<Vec<Event>, Failure> {
    create(
        &world.lock,
        &mut world.documents,
        &world.validator,
        &world.schemas,
        &world.texts,
        &mut world.records,
        &world.clock,
        input,
    )
}

fn update_input() -> UpdateInput {
    UpdateInput {
        path: path(),
        patch: "[]".to_owned(),
        concrete_path: None,
        next_commands: next_commands(),
    }
}

fn run_update(world: &mut World, input: UpdateInput) -> Result<Vec<Event>, Failure> {
    update(
        &world.lock,
        &mut world.documents,
        &world.validator,
        &world.schemas,
        &world.texts,
        &world.patcher,
        &mut world.records,
        &world.clock,
        input,
    )
}

fn title_change() -> Change {
    Change::replace(
        Pointer::new("/title").unwrap(),
        "\"定例会議\"".to_owned(),
        "\"週次会議\"".to_owned(),
        Reason::new("題名を週次にする"),
    )
}

/// 定例会議の文書が在り、patch で題名が週次会議になる世界。
fn world_with_document() -> World {
    let mut world = World::new();
    world
        .documents
        .files
        .insert("memo.json".to_owned(), memo("定例会議"));
    world.patcher.0 = Ok(Patched {
        content: memo("週次会議"),
        changes: vec![title_change()],
    });
    world
}

fn operation(world: &World, id: &str) -> Option<crate::ports::testing::Entry> {
    world
        .records
        .entries
        .iter()
        .find(|entry| entry.intent.id == OperationId::new(id).unwrap())
        .cloned()
}

fn file(world: &World, name: &str) -> Option<Vec<u8>> {
    world.documents.files.get(name).cloned()
}

// ---- 作成の成功 ----

#[test]
fn 作成に成功すると_文書が在り_記録に意図と確定が残り_判定を求める組がイベントで返る() {
    let mut world = World::new();
    let content = memo("定例会議");
    let events = run_create(&mut world, create_input(content.clone())).unwrap();
    let hash = ContentHash::of(&content);
    let entry = operation(&world, "create:1");
    let created = events.first().map(Event::to_json);
    let requested = events.get(1);
    let requested_json = requested.map(Event::to_json);
    let rules = requested_json
        .as_ref()
        .map(|json| material(json)["rules"].clone());
    let problems = unmet(&[
        ("イベントは 2 件", events.len() == 2),
        (
            "created が id ・ path ・ ハッシュを持つ",
            created.as_ref().is_some_and(|json| {
                json["event"] == "created"
                    && json["id"] == 1
                    && json["path"] == "memo.json"
                    && json["schemaId"] == MEMO
                    && json["contentHash"] == hash.as_str()
            }),
        ),
        (
            "judgment_requested が続くので created は next を持たない",
            created
                .as_ref()
                .is_some_and(|json| json.get("next").is_none()),
        ),
        (
            "created の instruction が続く judgment_requested の next を実行するよう伝える",
            created.as_ref().is_some_and(|json| {
                json["instruction"].as_str().is_some_and(|text| {
                    text.contains("続けて judgment_requested が出る。その next を実行する")
                })
            }),
        ),
        (
            "path に文書が在る",
            file(&world, "memo.json") == Some(content),
        ),
        (
            "一時ファイルは残らない",
            world.documents.temporaries.is_empty(),
        ),
        (
            "記録に意図の行が在る",
            entry
                .as_ref()
                .is_some_and(|e| e.intent.content_hash == hash),
        ),
        (
            "記録に確定の行が在る",
            entry
                .as_ref()
                .is_some_and(|e| e.confirmed_at == Some(Timestamp(1_700_000_000))),
        ),
        (
            "判定を求める組が rule と位置つきで返る",
            rules.as_ref().is_some_and(|rules| {
                rules.as_array().is_some_and(|list| list.len() == 1)
                    && rules[0]["id"] == "title-short"
                    && rules[0]["targets"][0]["location"] == "/title"
            }),
        ),
        (
            "judgment_requested は event ・ counts ・ text だけを持ち_prompt ・ hash ・ path ・ next のキーが無い",
            requested_json.as_ref().is_some_and(|json| {
                json.as_object().is_some_and(|object| {
                    object.keys().map(String::as_str).collect::<Vec<_>>()
                        == ["counts", "event", "text"]
                })
            }),
        ),
        (
            "判定の依頼の材料が、書いた内容のハッシュを持つ",
            requested_json
                .as_ref()
                .is_some_and(|json| material(json)["content_hash"] == hash.as_str()),
        ),
        (
            "text に hash と next が入る",
            requested_json.as_ref().is_some_and(|json| {
                let request = material(json);
                json["text"].as_str().is_some_and(|text| {
                    request["content_hash"]
                        .as_str()
                        .is_some_and(|hash| text.contains(hash))
                        && request["next"]
                            .as_str()
                            .is_some_and(|next| !next.is_empty() && text.contains(next))
                })
            }),
        ),
        (
            "判定の数は判定が無い 1 件",
            matches!(requested, Some(Event::JudgmentRequested { counts, .. }) if counts.unjudged == 1 && counts.verified == 0),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 同じ対象の判定が記録にあれば_作成で判定を求める組は返らない() {
    let mut world = World::new();
    let content = memo("定例会議");
    world.records.judgments.push(
        Judgment::new(
            title_target(&content),
            Verdict::Verified,
            JudgedBy::Ai,
            "20 文字以内",
        )
        .unwrap(),
    );
    let events = run_create(&mut world, create_input(content)).unwrap();
    assert_eq!(events.len(), 1);
}

// ---- 作成の失敗 ----

#[test]
fn 作成先に文書が在れば_file_exists_で_記録にも書かない() {
    let mut world = world_with_document();
    let failure = run_create(&mut world, create_input(memo("別"))).unwrap_err();
    let problems = unmet(&[
        (
            "code が file_exists",
            failure.code() == ErrorCode::FileExists,
        ),
        (
            "文書は変わらない",
            file(&world, "memo.json") == Some(memo("定例会議")),
        ),
        ("記録は空", world.records.entries.is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 機械的な検証に通らなければ_schema_violation_で_文書も記録も作らない() {
    let mut world = World::new();
    world.validator.violations = vec![semantic_agent_schema_domain::Violation::new(
        Pointer::new("/title").unwrap(),
        format!("{MEMO}#/properties/title/minLength"),
        "minLength: got 0, want 1".to_owned(),
    )];
    let failure = run_create(&mut world, create_input(memo(""))).unwrap_err();
    let problems = unmet(&[
        (
            "code が schema_violation",
            failure.code() == ErrorCode::SchemaViolation,
        ),
        (
            "文面に位置と理由が在る",
            failure.message().contains("/title") && failure.message().contains("minLength"),
        ),
        ("次にすることが空でない", !failure.next_action().is_empty()),
        (
            "値の位置を持つ",
            failure.instance_location().map(Pointer::as_str) == Some("/title"),
        ),
        (
            "キーワードの位置を持つ",
            failure.keyword_location() == Some("urn:example:memo:v1#/properties/title/minLength"),
        ),
        ("文書は作られない", file(&world, "memo.json").is_none()),
        ("記録は空", world.records.entries.is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 通し番号は払い出すたびに増える() {
    let mut world = World::new();
    let first = world.records.next_sequence().unwrap();
    let second = world.records.next_sequence().unwrap();
    assert_eq!((first, second), (1, 2));
}

#[test]
fn 拒否のイベントは_位置があるときだけ位置を持つ() {
    let located = Failure::new(ErrorCode::SchemaViolation, "memo.json", "m".to_owned(), "n")
        .with_instance_location(Pointer::new("/title").unwrap())
        .with_keyword_location("urn:example:memo:v1#/required".to_owned());
    let plain = Failure::new(ErrorCode::NotInGit, "", "m".to_owned(), "n");
    let json = |failure| {
        Event::Rejected(crate::Rejection::new(
            failure,
            "直す".to_owned(),
            "next".to_owned(),
        ))
        .to_json()
    };
    let (with_location, without_location) = (json(located), json(plain));
    let problems = unmet(&[
        (
            "instanceLocation",
            with_location["instanceLocation"] == "/title",
        ),
        (
            "absoluteKeywordLocation",
            with_location["absoluteKeywordLocation"] == "urn:example:memo:v1#/required",
        ),
        (
            "instruction は渡した文",
            with_location["instruction"] == "直す",
        ),
        (
            "位置が無ければキーを持たない",
            without_location.get("instanceLocation").is_none()
                && without_location.get("absoluteKeywordLocation").is_none(),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- 失敗の注入 ----

/// 書き込みに失敗したあとの、文書と記録の状態の問題。`document_written` は、文書が新しい内容で在るべきか。
fn after_failed_write(world: &World, document_written: bool) -> Vec<String> {
    let reported = unconfirmed_intent_failures(&world.records).unwrap();
    unmet(&[
        (
            "文書は無いか完全な内容で在る（書きかけが無い）",
            file(world, "memo.json") == document_written.then(|| memo("定例会議")),
        ),
        (
            "一時ファイルは残らない",
            world.documents.temporaries.is_empty(),
        ),
        (
            "意図が記録に残る",
            operation(world, "create:1")
                .is_some_and(|e| e.intent.content_hash == ContentHash::of(&memo("定例会議"))),
        ),
        (
            "確定が無いので未確定の一覧に出る",
            world.records.unconfirmed_intents().unwrap().len() == 1,
        ),
        (
            "読むときに write_unconfirmed として報告される",
            reported.len() == 1
                && reported[0].code() == ErrorCode::WriteUnconfirmed
                && reported[0].path() == "memo.json"
                && !reported[0].next_action().is_empty(),
        ),
    ])
}

#[test]
fn 一時ファイルの書き込み後に失敗すると_文書は作られず_意図が未確定として残る() {
    let mut world = World::new();
    world.documents.fail_at = Some(Stage::AfterTemporaryWrite);
    let result = run_create(&mut world, create_input(memo("定例会議")));
    assert!(result.is_err());
    assert_eq!(after_failed_write(&world, false), Vec::<String>::new());
}

#[test]
fn 名前の変更の前に失敗すると_文書は作られず_意図が未確定として残る() {
    let mut world = World::new();
    world.documents.fail_at = Some(Stage::BeforeRename);
    let result = run_create(&mut world, create_input(memo("定例会議")));
    assert!(result.is_err());
    assert_eq!(after_failed_write(&world, false), Vec::<String>::new());
}

#[test]
fn 確定の行の前に失敗すると_文書は完全な内容で在り_意図が未確定として残る() {
    let mut world = World::new();
    world.records.fail_confirmation = true;
    let result = run_create(&mut world, create_input(memo("定例会議")));
    assert!(result.is_err());
    assert_eq!(after_failed_write(&world, true), Vec::<String>::new());
}

#[test]
fn 更新の途中で失敗しても_元の文書は変わらず_意図が未確定として残る() {
    let mut world = world_with_document();
    world.documents.fail_at = Some(Stage::BeforeRename);
    let result = run_update(&mut world, update_input());
    let problems = unmet(&[
        ("失敗を返す", result.is_err()),
        (
            "元の文書のまま",
            file(&world, "memo.json") == Some(memo("定例会議")),
        ),
        (
            "一時ファイルは残らない",
            world.documents.temporaries.is_empty(),
        ),
        (
            "意図が未確定として報告される",
            unconfirmed_intent_failures(&world.records).unwrap().len() == 1,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- 更新 ----

#[test]
fn 更新に成功すると_差分を当てた内容になり_変更の1件が位置ごとに記録される() {
    let mut world = world_with_document();
    let events = run_update(&mut world, update_input()).unwrap();
    let entry = operation(&world, "update:1");
    let updated = events.first().map(Event::to_json);
    let problems = unmet(&[
        (
            "updated が新しい内容のハッシュを持つ",
            updated.is_some_and(|json| {
                json["event"] == "updated"
                    && json["contentHash"] == ContentHash::of(&memo("週次会議")).as_str()
            }),
        ),
        (
            "文書は差分を当てた内容",
            file(&world, "memo.json") == Some(memo("週次会議")),
        ),
        (
            "変更の1件が位置ごとに記録される",
            entry
                .as_ref()
                .is_some_and(|e| e.intent.changes == vec![title_change()]),
        ),
        (
            "確定の行が在る",
            entry.is_some_and(|e| e.confirmed_at.is_some()),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// 最初に読んだあと、`rival_from` 回目の読み取りから別の書き手の内容が見える世界で、更新を実行する。
fn update_while_racing(
    world: &mut World,
    rival_from: usize,
) -> (Result<Vec<Event>, Failure>, RacingDocuments) {
    let mut racing = RacingDocuments::new(
        std::mem::take(&mut world.documents),
        memo("別の書き手の題名"),
        rival_from,
    );
    let result = update(
        &world.lock,
        &mut racing,
        &world.validator,
        &world.schemas,
        &world.texts,
        &world.patcher,
        &mut world.records,
        &world.clock,
        update_input(),
    );
    (result, racing)
}

#[test]
fn 最初に読んだあとで別の書き手が書いていれば_意図を書く前に_hash_mismatch_で断る() {
    let mut world = world_with_document();
    let (result, racing) = update_while_racing(&mut world, 1);
    let failure = result.unwrap_err();
    let problems = unmet(&[
        (
            "code が hash_mismatch",
            failure.code() == ErrorCode::HashMismatch,
        ),
        (
            "文書は書かれない",
            racing.inner.files.get("memo.json") == Some(&memo("定例会議")),
        ),
        (
            "一時ファイルは残らない",
            racing.inner.temporaries.is_empty(),
        ),
        (
            "断った要求は記録に残らない",
            world.records.entries.is_empty(),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 意図を書いたあとに別の書き手が書いていれば_書く直前の確かめで断り_確定を書かない() {
    let mut world = world_with_document();
    let (result, racing) = update_while_racing(&mut world, 2);
    let failure = result.unwrap_err();
    let problems = unmet(&[
        (
            "code が hash_mismatch",
            failure.code() == ErrorCode::HashMismatch,
        ),
        (
            "文書は書かれない",
            racing.inner.files.get("memo.json") == Some(&memo("定例会議")),
        ),
        (
            "一時ファイルは残らない",
            racing.inner.temporaries.is_empty(),
        ),
        (
            "意図は残るが確定は無い",
            operation(&world, "update:1").is_some_and(|e| e.confirmed_at.is_none()),
        ),
        (
            "確定の無い意図は読むときに知らせる",
            unconfirmed_intent_failures(&world.records).unwrap().len() == 1,
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 書く直前に作成先へ別の書き手が書いていれば_file_exists_で断り_記録に残さない() {
    let mut world = World::new();
    let mut racing = RacingDocuments::new(
        std::mem::take(&mut world.documents),
        memo("別の書き手の題名"),
        1,
    );
    let failure = create(
        &world.lock,
        &mut racing,
        &world.validator,
        &world.schemas,
        &world.texts,
        &mut world.records,
        &world.clock,
        create_input(memo("定例会議")),
    )
    .unwrap_err();
    let problems = unmet(&[
        (
            "code が file_exists",
            failure.code() == ErrorCode::FileExists,
        ),
        ("文書は書かれない", racing.inner.files.is_empty()),
        ("記録は空", world.records.entries.is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 対象の文書が無ければ_file_not_found() {
    let mut world = World::new();
    let failure = run_update(&mut world, update_input()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::FileNotFound);
}

#[test]
fn 差分が当てられなければ_patch_not_applicable_で_文書は変わらない() {
    let mut world = world_with_document();
    world.patcher.0 = Err(Failure::new(
        ErrorCode::PatchNotApplicable,
        "memo.json",
        "/x が無い".to_owned(),
        "path を直す",
    ));
    let failure = run_update(&mut world, update_input()).unwrap_err();
    let problems = unmet(&[
        (
            "code が patch_not_applicable",
            failure.code() == ErrorCode::PatchNotApplicable,
        ),
        (
            "文書は変わらない",
            file(&world, "memo.json") == Some(memo("定例会議")),
        ),
        ("記録は空", world.records.entries.is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- ロック ----

#[test]
fn 書く操作は_ロックを1回取り_書き終えたあとに放す() {
    let mut world = World::new();
    run_create(&mut world, create_input(memo("定例会議"))).unwrap();
    assert_eq!(world.lock.sequence(), vec!["acquired", "released"]);
}

#[test]
fn 書く前に断った操作は_ロックを取らない() {
    let mut world = World::new();
    world.validator.violations = vec![semantic_agent_schema_domain::Violation::new(
        Pointer::new("/title").unwrap(),
        format!("{MEMO}#/properties/title/minLength"),
        "minLength: got 0, want 1".to_owned(),
    )];
    run_create(&mut world, create_input(memo(""))).unwrap_err();
    assert_eq!(world.lock.sequence(), Vec::<&str>::new());
}

#[test]
fn 書く途中で失敗しても_ロックは放される() {
    let mut world = World::new();
    world.documents.fail_at = Some(Stage::BeforeRename);
    run_create(&mut world, create_input(memo("定例会議"))).unwrap_err();
    assert_eq!(world.lock.sequence(), vec!["acquired", "released"]);
}

// ---- 変更と理由 ----

#[test]
fn 作成は_ルートを含むすべての位置を_add_の_change_として_作成の理由つきで記録する() {
    let mut world = World::new();
    run_create(&mut world, create_input(memo("定例会議"))).unwrap();
    let changes = operation(&world, "create:1")
        .map(|entry| entry.intent.changes)
        .unwrap_or_default();
    let rows: Vec<(&str, ChangeOp, &str)> = changes
        .iter()
        .map(|change| {
            (
                change.instance_location().as_str(),
                change.op(),
                change.reason().as_str(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("", ChangeOp::Add, "メモを作る"),
            ("/$schema", ChangeOp::Add, "メモを作る"),
            ("/title", ChangeOp::Add, "メモを作る"),
        ]
    );
}

#[test]
fn 更新は_差分の理由を_その操作の_change_に付けて記録する() {
    let mut world = world_with_document();
    run_update(&mut world, update_input()).unwrap();
    let reasons: Vec<String> = operation(&world, "update:1")
        .map(|entry| entry.intent.changes)
        .unwrap_or_default()
        .iter()
        .map(|change| change.reason().as_str().to_owned())
        .collect();
    assert_eq!(reasons, vec!["題名を週次にする".to_owned()]);
}

/// 定例会議の題名についての判定を、記録に追記する。
fn record_title_judgment(world: &mut World, verdict: Verdict, reason: &str) -> Judgment {
    let judgment = Judgment::new(
        title_target(&memo("定例会議")),
        verdict,
        JudgedBy::Ai,
        reason,
    )
    .unwrap();
    world.records.judgments.push(judgment.clone());
    judgment
}

fn fixed_of_update(world: &World) -> Vec<Option<String>> {
    operation(world, "update:1")
        .map(|entry| entry.intent.changes)
        .unwrap_or_default()
        .iter()
        .map(|change| change.fixed().map(ToString::to_string))
        .collect()
}

#[test]
fn 変えた位置の最新の判定が_violated_なら_更新の_change_はその判定と結び付く() {
    let mut world = world_with_document();
    let violated = record_title_judgment(&mut world, Verdict::Violated, "長すぎる");
    run_update(&mut world, update_input()).unwrap();
    assert_eq!(
        fixed_of_update(&world),
        vec![Some(violated.id().to_string())]
    );
}

#[test]
fn 変えた位置に_violated_があっても_その後の判定が_verified_なら_結び付かない() {
    let mut world = world_with_document();
    record_title_judgment(&mut world, Verdict::Violated, "長すぎる");
    record_title_judgment(&mut world, Verdict::Verified, "直った");
    run_update(&mut world, update_input()).unwrap();
    assert_eq!(fixed_of_update(&world), vec![None]);
}

#[test]
fn 変えた位置に判定が無ければ_結び付かない() {
    let mut world = world_with_document();
    run_update(&mut world, update_input()).unwrap();
    assert_eq!(fixed_of_update(&world), vec![None]);
}

// ---- prompt ----

#[test]
fn 作成の_prompt_は_具体スキーマの_x_prompt_を_位置つきの_steps_にして_response_に具体スキーマを持つ()
 {
    let world = World::new();
    let event = generation_requested(&world.schemas, &path(), MEMO, &next_commands()).unwrap();
    let json = event.to_json();
    let locations: Vec<&str> = json["prompt"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["keywordLocation"].as_str().unwrap())
        .collect();
    let problems = unmet(&[
        (
            "event が generation_requested",
            json["event"] == "generation_requested",
        ),
        (
            "steps が位置の順",
            locations == vec!["#", "#/properties/title"],
        ),
        (
            "step が意味 ・ いつ ・ 規則を持つ",
            json["prompt"]["steps"][1]["x-prompt"]["rules"][0]["id"] == "title-short",
        ),
        (
            "step が title を持つ",
            json["prompt"]["steps"][1]["title"] == "題名",
        ),
        (
            "response が具体スキーマ",
            json["prompt"]["response"]["$id"] == MEMO,
        ),
        (
            "next が response を渡すコマンド行",
            json["prompt"]["next"].as_str().is_some_and(|next| {
                next.starts_with("semantic-agent-schema create memo.json --schemas schemas --json")
            }),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 参照先の定義は_作成の_prompt_の_response_に_defs_として取り込まれる() {
    let mut world = World::new();
    let schema = serde_json::json!({
        "$id": "urn:example:order:v1",
        "properties": {"memo": {"$ref": MEMO}}
    });
    world
        .schemas
        .schemas
        .insert("urn:example:order:v1".to_owned(), schema.to_string());
    let reference = ReferencingSchemas {
        inner: world.schemas,
        reference: MEMO,
    };
    let event = generation_requested(
        &reference,
        &path(),
        "urn:example:order:v1",
        &next_commands(),
    )
    .unwrap();
    let json = event.to_json();
    let problems = unmet(&[
        (
            "defs に参照先が $id で入る",
            json["prompt"]["response"]["$defs"][MEMO]["$id"] == MEMO,
        ),
        (
            "参照先の x-prompt が steps に入る",
            json["prompt"]["steps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|step| step["keywordLocation"] == format!("#/$defs/{MEMO}/properties/title")),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// どのスキーマも `reference` を参照するとする Schemas。
struct ReferencingSchemas {
    inner: crate::ports::testing::MemSchemas,
    reference: &'static str,
}

impl crate::ports::Schemas for ReferencingSchemas {
    fn definition(
        &self,
        schema_id: &str,
    ) -> Result<semantic_agent_schema_domain::SchemaDefinition, Failure> {
        self.inner.definition(schema_id)
    }

    fn referenced_definitions(
        &self,
        schema_id: &str,
    ) -> Result<Vec<semantic_agent_schema_domain::SchemaDefinition>, Failure> {
        let own = schema_id == self.reference;
        let target = self.inner.definition(self.reference)?;
        Ok(vec![target].into_iter().filter(|_| !own).collect())
    }
}

#[test]
fn 更新の_prompt_は_x_prompt_が当たった位置と_欄の_rule_を材料にする() {
    let world = world_with_document();
    let event = update_requested(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.records,
        &world.texts,
        &path(),
        &[],
        &next_commands(),
    )
    .unwrap();
    let json = event.to_json();
    let request = material(&json);
    let problems = unmet(&[
        (
            "event が update_requested",
            json["event"] == "update_requested",
        ),
        (
            "イベントは event と text だけを持ち_prompt ・ hash ・ path ・ next のキーが無い",
            json.as_object().is_some_and(|object| {
                object.keys().map(String::as_str).collect::<Vec<_>>() == ["event", "text"]
            }),
        ),
        (
            "steps が位置と欄の意味",
            request["steps"]
                == serde_json::json!([{"instance_location": "/title", "meaning": "メモの題名"}]),
        ),
        (
            "rules が欄の rule と位置",
            request["rules"][0]["id"] == "title-short"
                && request["rules"][0]["targets"][0]["location"] == "/title",
        ),
        (
            "violations は無い",
            request["violations"] == serde_json::json!([]),
        ),
        (
            "材料の next は update のコマンド行",
            request["next"]
                .as_str()
                .is_some_and(|next| next.starts_with("semantic-agent-schema update memo.json")),
        ),
        (
            "text に next が入る",
            json["text"].as_str().is_some_and(|text| {
                request["next"]
                    .as_str()
                    .is_some_and(|next| text.contains(next))
            }),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 違反がある更新の_prompt_は_違反の位置だけを直す位置にして_違反を材料にする() {
    let world = world_with_document();
    let violation = semantic_agent_schema_domain::Violation::new(
        Pointer::new("/title").unwrap(),
        format!("{MEMO}#/properties/title/minLength"),
        "minLength: got 0, want 1".to_owned(),
    );
    let event = update_requested(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.records,
        &world.texts,
        &path(),
        &[violation],
        &next_commands(),
    )
    .unwrap();
    let request = material(&event.to_json());
    let problems = unmet(&[
        (
            "violations が機械的な違反 1 件",
            request["violations"]
                == serde_json::json!([{
                    "rule": format!("{MEMO}#/properties/title/minLength"),
                    "instance_location": "/title",
                    "by": "machine",
                    "reason": "minLength: got 0, want 1",
                    "related_fields": []
                }]),
        ),
        (
            "steps が違反の位置",
            request["steps"][0]["instance_location"] == "/title",
        ),
        (
            "機械的な違反だけなので rule の節は無い",
            request["rules"] == serde_json::json!([]),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 記録の_ai_の違反だけを直す位置にし_理由と_rule_の節を材料に載せる() {
    let mut world = world_with_document();
    world.records.judgments.push(
        Judgment::new(
            title_target(&memo("定例会議")),
            Verdict::Violated,
            JudgedBy::Ai,
            "題名が長すぎる",
        )
        .unwrap(),
    );
    let event = update_requested(
        &world.documents,
        &world.validator,
        &world.schemas,
        &world.records,
        &world.texts,
        &path(),
        &[],
        &next_commands(),
    )
    .unwrap();
    let request = material(&event.to_json());
    let problems = unmet(&[
        (
            "violations は AI の違反 1 件",
            request["violations"]
                == serde_json::json!([{
                    "rule": "title-short",
                    "instance_location": "/title",
                    "by": "ai",
                    "reason": "題名が長すぎる",
                    "related_fields": []
                }]),
        ),
        (
            "steps は違反の位置だけ",
            request["steps"]
                == serde_json::json!([{"instance_location": "/title", "meaning": "メモの題名"}]),
        ),
        (
            "rules は違反した rule の節",
            request["rules"]
                .as_array()
                .is_some_and(|list| list.len() == 1)
                && request["rules"][0]["id"] == "title-short"
                && request["rules"][0]["targets"][0]["location"] == "/title",
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- 未確定の報告 ----

#[test]
fn 確定のある操作は_未確定として報告されない() {
    let mut world = World::new();
    run_create(&mut world, create_input(memo("定例会議"))).unwrap();
    assert_eq!(
        unconfirmed_intent_failures(&world.records).unwrap(),
        Vec::<Failure>::new()
    );
}

#[test]
fn 検証に通らず断った作成は_通し番号を使わない() {
    let mut world = World::new();
    world.validator.violations = vec![semantic_agent_schema_domain::Violation::new(
        Pointer::new("/title").unwrap(),
        format!("{MEMO}#/properties/title/minLength"),
        "minLength: got 0, want 1".to_owned(),
    )];
    run_create(&mut world, create_input(memo(""))).unwrap_err();
    assert_eq!(world.records.issued_sequence, 0);
}

// ---- 生成の依頼（describe） ----

fn described(world: &World) -> serde_json::Value {
    let event = describe(
        &world.schemas,
        &world.texts,
        &path(),
        MEMO,
        &next_commands(),
    )
    .unwrap();
    assert_eq!(event.to_json()["event"], "described");
    material(&event.to_json())
}

#[test]
fn 生成の依頼は_文書の目的を持つ() {
    let world = World::new();
    assert_eq!(described(&world)["purpose"], "メモ 1 件");
}

#[test]
fn 生成の依頼は_x_prompt_を持つサブスキーマを_位置の順に_1回ずつ並べる() {
    let world = World::new();
    let steps = described(&world)["steps"].clone();
    let locations: Vec<&str> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["keyword_location"].as_str().unwrap())
        .collect();
    assert_eq!(locations, ["#", "#/properties/title"]);
}

#[test]
fn 生成の依頼の位置は_意味と_rule_を持つ() {
    let world = World::new();
    let step = described(&world)["steps"][1].clone();
    assert_eq!(
        (step["meaning"].clone(), step["rules"][0]["id"].clone()),
        (
            serde_json::json!("メモの題名"),
            serde_json::json!("title-short")
        )
    );
}

#[test]
fn 生成の依頼の文書の形は_x_prompt_を持たず_x_prompt_が材料の中で_2回にならない() {
    let world = World::new();
    let shape = described(&world)["shape"].as_str().unwrap().to_owned();
    assert!(!shape.contains("x-prompt") && shape.contains("\"題名\""));
}

#[test]
fn 生成の依頼の_next_は_作成の呼び出し() {
    let world = World::new();
    assert!(
        described(&world)["next"]
            .as_str()
            .is_some_and(|next| next.starts_with("semantic-agent-schema create memo.json"))
    );
}

#[test]
fn 生成の依頼は_文書も記録も変えない() {
    let world = World::new();
    described(&world);
    assert_eq!(
        (
            world.documents.files.len(),
            world.records.entries.len(),
            world.records.operations.len()
        ),
        (0, 0, 0)
    );
}

#[test]
fn 生成の依頼は_具体スキーマが無ければ_schema_not_found() {
    let world = World::new();
    let failure = describe(
        &world.schemas,
        &world.texts,
        &path(),
        "urn:example:none:v1",
        &next_commands(),
    )
    .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::SchemaNotFound);
}
