//! 書く操作の、代役を使わない試験。実際の recordstore（一時ディレクトリの SQLite）と、実際の schemacheck と、
//! 実際のファイルを使う Documents で、作成 → 更新の流れを通す。試験ごとに別の一時ディレクトリを作る。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use common::TestDir;
use semantic_agent_schema_adapters::outbound::clock::SystemClock;
use semantic_agent_schema_adapters::outbound::documents::FsDocuments;
use semantic_agent_schema_adapters::outbound::patcher::JsonPatcher;
use semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck;
use semantic_agent_schema_adapters::outbound::write_lock::FileWriteLock;
use semantic_agent_schema_adapters::rejection::rejection_for;
use semantic_agent_schema_application::ports::{Documents, Records, Validator};
use semantic_agent_schema_application::{
    CreateInput, Event, FollowerCounts, HistoryQuery, JudgmentResponse, LogQuery, NextCommands,
    Rendered, ReviewCounts, Reviewed, SearchCondition, SemanticValidateInput, Unrecorded,
    UpdateInput, ValidateInput, create, describe, generation_requested, history, log,
    search_by_conditions, search_requested, semantic_validate, unconfirmed_intent_failures, update,
    update_requested, validate,
};
use semantic_agent_schema_domain::{
    ContentHash, Document, ErrorCode, OperationId, Path, Pointer, Reason, ReceivedJudgment,
    Verdict, Violation, ids,
};

const CONTENT: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"定例会議\"\n}\n";
const UPDATED: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"週次会議\"\n}\n";
const EDITED: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"外で直した\"\n}\n";
const PATCH: &str =
    r#"[{"op": "replace", "path": "/title", "value": "週次会議", "reason": "週次になった"}]"#;

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: semantic_agent_schema_application::Surface::Cli,
    }
}

fn path() -> Path {
    Path::new("memo.json").unwrap()
}

fn lock(dir: &TestDir) -> FileWriteLock {
    FileWriteLock::new(dir.root().join("write.lock"))
}

fn create_memo(dir: &TestDir) -> Result<Vec<Event>, semantic_agent_schema_domain::Failure> {
    create(
        &lock(dir),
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
}

fn update_memo(dir: &TestDir) -> Result<Vec<Event>, semantic_agent_schema_domain::Failure> {
    update_with(dir, PATCH)
}

fn update_with(
    dir: &TestDir,
    patch: &str,
) -> Result<Vec<Event>, semantic_agent_schema_domain::Failure> {
    update(
        &lock(dir),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &JsonPatcher,
        &mut dir.records(),
        &SystemClock,
        UpdateInput {
            path: path(),
            patch: patch.to_owned(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
}

fn operation_id(value: &str) -> OperationId {
    OperationId::new(value).unwrap()
}

/// 成り立たなかった条件の名前の一覧。
fn unmet(conditions: &[(&str, bool)]) -> Vec<String> {
    conditions
        .iter()
        .filter(|(_, held)| !held)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

#[test]
fn 作成して更新すると_文書と記録とイベントが実物でそろう() {
    let dir = TestDir::new("write-flow");
    let created = create_memo(&dir).unwrap();
    let after_create = dir.read("memo.json");
    let updated = update_memo(&dir).unwrap();
    let records = dir.records();
    let create_record = records.find_operation(&operation_id("create:1")).unwrap();
    let update_record = records.find_operation(&operation_id("update:2")).unwrap();
    let problems = unmet(&[
        (
            "作成のイベントは created と judgment_requested",
            matches!(
                created.as_slice(),
                [Event::Created(_), Event::JudgmentRequested { .. }]
            ),
        ),
        (
            "作成で文書が書かれる",
            after_create.as_deref() == Some(CONTENT),
        ),
        (
            "更新のイベントは updated と judgment_requested",
            matches!(
                updated.as_slice(),
                [Event::Updated(_), Event::JudgmentRequested { .. }]
            ),
        ),
        (
            "更新で文書が差分を当てた内容になる",
            dir.read("memo.json").as_deref() == Some(UPDATED),
        ),
        ("一時ファイルが残らない", dir.leftovers().is_empty()),
        (
            "作成の記録に意図と確定が在る",
            create_record.intent_hash == Some(ContentHash::of(CONTENT.as_bytes()))
                && create_record.confirmed_at.is_some(),
        ),
        (
            "更新の記録に意図と確定が在る",
            update_record.intent_hash == Some(ContentHash::of(UPDATED.as_bytes()))
                && update_record.confirmed_at.is_some(),
        ),
        (
            "更新の記録に変更の 1 件が在る",
            update_record.changes.len() == 1
                && update_record.changes[0].instance_location().as_str() == "/title",
        ),
        (
            "確定のない意図は無い",
            unconfirmed_intent_failures(&records).unwrap().is_empty(),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// 最初に文書を読んだ直後に、外のエディターが同じファイルを書き換えた状態にする Documents。実際のファイルを使う。
struct EditedAfterFirstRead {
    inner: FsDocuments,
    root: std::path::PathBuf,
    edited: AtomicBool,
}

impl Documents for EditedAfterFirstRead {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, semantic_agent_schema_domain::Failure> {
        let content = self.inner.read(path)?;
        if !self.edited.swap(true, Ordering::SeqCst) {
            std::fs::write(self.root.join(path.as_str()), EDITED).unwrap();
        }
        Ok(content)
    }

    fn write_temporary(
        &mut self,
        path: &Path,
        content: &[u8],
    ) -> Result<(), semantic_agent_schema_domain::Failure> {
        self.inner.write_temporary(path, content)
    }

    fn sync_temporary(&mut self, path: &Path) -> Result<(), semantic_agent_schema_domain::Failure> {
        self.inner.sync_temporary(path)
    }

    fn rename_temporary(
        &mut self,
        path: &Path,
    ) -> Result<(), semantic_agent_schema_domain::Failure> {
        self.inner.rename_temporary(path)
    }

    fn remove_temporary(
        &mut self,
        path: &Path,
    ) -> Result<(), semantic_agent_schema_domain::Failure> {
        self.inner.remove_temporary(path)
    }
}

#[test]
fn 最初に読んだあとにファイルが変わると_hash_mismatch_で_変えた内容は残り_更新の記録は無い() {
    let dir = TestDir::new("write-flow-stale");
    create_memo(&dir).unwrap();
    let failure = update(
        &lock(&dir),
        &mut EditedAfterFirstRead {
            inner: dir.documents(),
            root: dir.root().to_path_buf(),
            edited: AtomicBool::new(false),
        },
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &JsonPatcher,
        &mut dir.records(),
        &SystemClock,
        UpdateInput {
            path: path(),
            patch: PATCH.to_owned(),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap_err();
    let problems = unmet(&[
        (
            "code が hash_mismatch",
            failure.code() == ErrorCode::HashMismatch,
        ),
        (
            "外で書き換えた内容が残る（更新は書かない）",
            dir.read("memo.json").as_deref() == Some(EDITED),
        ),
        (
            "更新の記録は無い",
            dir.records()
                .find_operation(&operation_id("update:2"))
                .is_err(),
        ),
        (
            "確定の無い意図は無い",
            unconfirmed_intent_failures(&dir.records())
                .unwrap()
                .is_empty(),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn すでに文書が在る_path_に作成すると_file_exists_で_実際の文書は変わらない() {
    let dir = TestDir::new("write-flow-exists");
    create_memo(&dir).unwrap();
    let failure = create_memo(&dir).unwrap_err();
    let problems = unmet(&[
        (
            "code が file_exists",
            failure.code() == ErrorCode::FileExists,
        ),
        (
            "文書は変わらない",
            dir.read("memo.json").as_deref() == Some(CONTENT),
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

// ---- イベントを event.schema.json に通す ----

/// Event の全部の種類の名前。`name_of` の match が全部を網羅するので、種類を足すとここもコンパイルで気づく。
const ALL_EVENTS: [&str; 18] = [
    "generation_requested",
    "described",
    "update_requested",
    "improvement_requested",
    "nothing_to_improve",
    "created",
    "updated",
    "validated",
    "judgment_requested",
    "judged",
    "search_requested",
    "found",
    "listed",
    "rendered",
    "operation_listed",
    "unrecorded",
    "reviewed",
    "rejected",
];

fn name_of(event: &Event) -> &'static str {
    match event {
        Event::GenerationRequested(_) => "generation_requested",
        Event::Described(_) => "described",
        Event::UpdateRequested(_) => "update_requested",
        Event::ImprovementRequested(_) => "improvement_requested",
        Event::NothingToImprove { .. } => "nothing_to_improve",
        Event::Created(_) => "created",
        Event::Updated(_) => "updated",
        Event::Validated(_) => "validated",
        Event::JudgmentRequested { .. } => "judgment_requested",
        Event::Judged(_) => "judged",
        Event::SearchRequested(_) => "search_requested",
        Event::Found(_) => "found",
        Event::Listed(_) => "listed",
        Event::Rendered(_) => "rendered",
        Event::OperationListed(_) => "operation_listed",
        Event::Unrecorded(_) => "unrecorded",
        Event::Reviewed(_) => "reviewed",
        Event::Rejected(_) => "rejected",
    }
}

/// 実物の流れで作った、種類ごとのイベント。
fn one_of_each(dir: &TestDir) -> Vec<Event> {
    let mut events = create_memo(dir).unwrap();
    events.extend(update_memo(dir).unwrap());
    events.push(
        describe(
            &dir.schemas(),
            &dir.texts(),
            &path(),
            "urn:example:memo:v1",
            &next_commands(),
        )
        .unwrap(),
    );
    events.push(
        generation_requested(
            &dir.schemas(),
            &path(),
            "urn:example:memo:v1",
            &next_commands(),
        )
        .unwrap(),
    );
    let violation = Violation::new(
        Pointer::new("/title").unwrap(),
        "urn:example:memo:v1#/properties/title/minLength".to_owned(),
        "minLength: got 0, want 1".to_owned(),
    );
    events.push(
        update_requested(
            &dir.documents(),
            &dir.schemas(),
            &dir.schemas(),
            &dir.records(),
            &dir.texts(),
            &path(),
            &[violation],
            &next_commands(),
        )
        .unwrap(),
    );
    events.push(Event::ImprovementRequested(
        "# 改善の依頼（improvement request）\n".to_owned(),
    ));
    events.push(Event::NothingToImprove {
        schema_id: "urn:example:memo:v1".to_owned(),
        instruction: "schemas/memo.json に、改善するものが無い".to_owned(),
    });
    events.extend(read_events(dir));
    events.push(Event::Rendered(Rendered {
        path: path(),
        out: Path::new("site/memo.html").unwrap(),
    }));
    events.push(Event::Unrecorded(Unrecorded {
        path: path(),
        content_hash: ContentHash::of(b"now"),
        recorded_hash: ContentHash::of(b"recorded"),
        operation: "update:2".to_owned(),
    }));
    events.push(Event::Reviewed(Reviewed {
        path: path(),
        out: Path::new("review/memo.html").unwrap(),
        counts: ReviewCounts::default(),
        followers: Some(FollowerCounts {
            not_rejudged: 1,
            relaxed: 0,
        }),
    }));
    let failure = update_with(
        dir,
        r#"[{"op": "remove", "path": "/none", "reason": "無い位置を消す"}]"#,
    )
    .unwrap_err();
    events.push(Event::Rejected(rejection_for(
        failure,
        "semantic-agent-schema update memo.json".to_owned(),
    )));
    events
}

/// 読む操作のイベント。更新のあとの文書で、検証 ・ 意味的な検証 ・ 検索 ・ 記録の参照を実物で通す。
/// 機械的な違反のある検証と、違反のある意味的な検証の枝も通す。
fn read_events(dir: &TestDir) -> Vec<Event> {
    let hash = ContentHash::of(UPDATED.as_bytes());
    let mut events = validate(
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
    .unwrap();
    events.extend(
        semantic_validate(
            &dir.documents(),
            &dir.schemas(),
            &dir.schemas(),
            &mut dir.records(),
            &SystemClock,
            SemanticValidateInput {
                path: path(),
                response: JudgmentResponse {
                    content_hash: hash.clone(),
                    judgments: vec![ReceivedJudgment {
                        rule_id: "title-short".to_owned(),
                        instance_location: Pointer::new("/title").unwrap(),
                        verdict: Verdict::Violated,
                        reason: "長すぎる".to_owned(),
                    }],
                },
                next_commands: next_commands(),
            },
        )
        .unwrap(),
    );
    let range = vec![path()];
    events.push(
        search_requested(
            &dir.documents(),
            &dir.schemas(),
            &range,
            "問い",
            &next_commands(),
        )
        .unwrap(),
    );
    events.push(
        search_by_conditions(
            &dir.documents(),
            &range,
            &[SearchCondition {
                pointer: Pointer::new("/title").unwrap(),
                value: serde_json::json!("週次会議"),
            }],
        )
        .unwrap(),
    );
    events.extend(
        log(
            &dir.records(),
            LogQuery::List {
                paths: Vec::new(),
                limit: None,
            },
        )
        .unwrap()
        .events,
    );
    events.extend(
        log(
            &dir.records(),
            LogQuery::ById(OperationId::new("judge:4").unwrap()),
        )
        .unwrap()
        .events,
    );
    events.extend(
        history(&dir.documents(), &dir.records(), &HistoryQuery::default())
            .unwrap()
            .events,
    );
    events
}

/// event.schema.json に通らなかったイベントの説明。
fn event_violations(events: &[Event]) -> Vec<String> {
    let check = SchemaCheck::new(Vec::new()).unwrap();
    events
        .iter()
        .flat_map(|event| {
            let document = Document::new(path(), event.to_json().to_string().into_bytes());
            check
                .check(ids::EVENT, &document)
                .unwrap()
                .into_iter()
                .map(|violation| {
                    format!(
                        "{}: {} {}",
                        name_of(event),
                        violation.instance_location(),
                        violation.message()
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn イベントの全部の種類が_event_schema_json_に通る() {
    let dir = TestDir::new("event-schema");
    let events = one_of_each(&dir);
    let mut names: Vec<&str> = events.iter().map(name_of).collect();
    names.sort_unstable();
    names.dedup();
    let mut expected = ALL_EVENTS.to_vec();
    expected.sort_unstable();
    assert_eq!(names, expected);
    assert_eq!(event_violations(&events), Vec::<String>::new());
}
