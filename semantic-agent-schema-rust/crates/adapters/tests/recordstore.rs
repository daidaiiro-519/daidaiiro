//! 操作の記録（recordstore）の試験。試験ごとに、別の一時ディレクトリと別の SQLite を作る。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rusqlite::{Connection, types::ValueRef};
use semantic_agent_schema_adapters::outbound::recordstore::RecordStore;
use semantic_agent_schema_application::ports::Records;
use semantic_agent_schema_domain::{
    Change, ContentHash, Document, ErrorCode, JudgedBy, Judgment, JudgmentTarget, OperationId,
    OperationKind, Path, Pointer, RulePair, Timestamp, Validation, Verdict, Violation, WriteIntent,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// 試験ごとの一時ディレクトリ。落とすときに消す。
struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("recordstore-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("records.sqlite")
    }

    fn store(&self) -> RecordStore {
        RecordStore::open(&self.file()).unwrap()
    }

    fn raw(&self) -> Connection {
        Connection::open(self.file()).unwrap()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const AT: Timestamp = Timestamp(1_700_000_000);

fn pointer(value: &str) -> Pointer {
    Pointer::new(value).unwrap()
}

fn path(value: &str) -> Path {
    Path::new(value).unwrap()
}

fn operation(value: &str) -> OperationId {
    OperationId::new(value).unwrap()
}

fn target(query: &str, file: &str, location: &str, value: &str) -> JudgmentTarget {
    JudgmentTarget::new(
        ContentHash::of(query.as_bytes()),
        &format!("rule-{query}"),
        path(file),
        pointer(location),
        ContentHash::of(value.as_bytes()),
    )
}

/// 既定の対象。query は q、path は a.json、位置は /p、値は 1。
fn base() -> JudgmentTarget {
    target("q", "a.json", "/p", "1")
}

fn judgment(target: JudgmentTarget, verdict: Verdict, reason: &str) -> Judgment {
    Judgment::new(target, verdict, JudgedBy::Ai, reason).unwrap()
}

fn pair_of(target: &JudgmentTarget) -> (RulePair, JudgmentTarget) {
    (
        RulePair::new("r".to_owned(), target.instance_location().clone()),
        target.clone(),
    )
}

fn validation_of(
    id: &str,
    kind: OperationKind,
    document: &Document,
    violations: Vec<Violation>,
    judgments: &[Judgment],
) -> Validation {
    let current: Vec<(RulePair, JudgmentTarget)> = judgments
        .iter()
        .map(|judgment| pair_of(judgment.target()))
        .collect();
    Validation::new(
        operation(id),
        kind,
        document,
        "urn:test:c:v1",
        violations,
        judgments,
        &current,
    )
    .unwrap()
}

fn document(file: &str, content: &[u8]) -> Document {
    Document::new(path(file), content.to_vec())
}

fn append(store: &mut RecordStore, id: &str, judgments: &[Judgment]) {
    let validation = validation_of(
        id,
        OperationKind::SemanticValidate,
        &document("a.json", b"{}"),
        vec![],
        judgments,
    );
    store
        .append_validation(&validation, judgments, "model-x", AT)
        .unwrap();
}

fn intent(id: &str, content: &[u8], changes: Vec<Change>) -> WriteIntent {
    WriteIntent {
        id: operation(id),
        kind: OperationKind::Update,
        path: path("a.json"),
        schema_id: "urn:test:c:v1".to_owned(),
        content_hash: ContentHash::of(content),
        changes,
    }
}

/// どの表にも行が在る記録を作る。
fn filled(dir: &TestDir) {
    let mut store = dir.store();
    store.next_sequence().unwrap();
    let change = Change::replace(pointer("/p"), "1".to_owned(), "2".to_owned());
    store
        .write_intent(&intent("op-1", b"{\"p\":2}", vec![change]), AT)
        .unwrap();
    store.write_confirmation(&operation("op-1"), AT).unwrap();
    let judgments = [judgment(base(), Verdict::Verified, "理由")];
    let violation = Violation::new(pointer("/p"), "/type".to_owned(), "型が違う".to_owned());
    let validation = validation_of(
        "op-1",
        OperationKind::Update,
        &document("a.json", b"{\"p\":2}"),
        vec![violation],
        &judgments,
    );
    store
        .append_validation(&validation, &judgments, "model-x", AT)
        .unwrap();
}

/// 更新と削除が拒否されなかった表を、`表 更新` ・ `表 削除` の形で返す。
fn mutations_not_rejected(raw: &Connection) -> Vec<String> {
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut problems = Vec::new();
    for table in tables {
        for (label, sql) in [
            ("更新", format!("UPDATE {table} SET rowid = rowid")),
            ("削除", format!("DELETE FROM {table}")),
        ] {
            match raw.execute(&sql, []) {
                Ok(_) => problems.push(format!("{table} {label}")),
                Err(error) if error.to_string().contains("追記だけである") => {}
                Err(error) => problems.push(format!("{table} {label}：別の理由 {error}")),
            }
        }
    }
    problems
}

/// 全表の全行の、列の値のバイト数の合計。
fn stored_bytes(raw: &Connection) -> usize {
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables.iter().map(|table| table_bytes(raw, table)).sum()
}

fn table_bytes(raw: &Connection, table: &str) -> usize {
    let mut statement = raw.prepare(&format!("SELECT * FROM {table}")).unwrap();
    let columns = statement.column_count();
    let mut rows = statement.query([]).unwrap();
    let mut total = 0;
    while let Some(row) = rows.next().unwrap() {
        total += (0..columns)
            .map(|column| match row.get_ref(column).unwrap() {
                ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.len(),
                ValueRef::Integer(_) | ValueRef::Real(_) => 8,
                ValueRef::Null => 0,
            })
            .sum::<usize>();
    }
    total
}

/// 文字列を含む列が在る表を返す（文書の全文が入っていないことの確認）。
fn tables_containing(raw: &Connection, needle: &str) -> Vec<String> {
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables
        .into_iter()
        .filter(|table| table_has_text(raw, table, needle))
        .collect()
}

fn table_has_text(raw: &Connection, table: &str, needle: &str) -> bool {
    let mut statement = raw.prepare(&format!("SELECT * FROM {table}")).unwrap();
    let columns = statement.column_count();
    let mut rows = statement.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let hit = (0..columns).any(|column| match row.get_ref(column).unwrap() {
            ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).contains(needle),
            _ => false,
        });
        if hit {
            return true;
        }
    }
    false
}

fn count(raw: &Connection, table: &str) -> i64 {
    raw.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn 追記専用_どの表でも更新と削除が拒否される() {
    let dir = TestDir::new();
    filled(&dir);
    assert_eq!(mutations_not_rejected(&dir.raw()), Vec::<String>::new());
}

#[test]
fn 追記専用の試験は_どの表にも行が在る記録で行う() {
    let dir = TestDir::new();
    filled(&dir);
    let raw = dir.raw();
    let empty: Vec<&str> = [
        "sequences",
        "operations",
        "intents",
        "confirmations",
        "changes",
        "judgments",
        "operation_judgments",
        "validations",
    ]
    .into_iter()
    .filter(|table| count(&raw, table) == 0)
    .collect();
    assert_eq!(empty, Vec::<&str>::new());
}

#[test]
fn 版は_1_で作られる() {
    let dir = TestDir::new();
    drop(dir.store());
    let version: i64 = dir
        .raw()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
}

#[test]
fn 対象が同じなら当たる() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let stored = judgment(base(), Verdict::Violated, "理由");
    append(&mut store, "op-1", std::slice::from_ref(&stored));
    assert_eq!(store.find_judgment(&base()).unwrap(), Some(stored));
}

#[test]
fn path_が違えば当たらない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "r")],
    );
    assert_eq!(
        store
            .find_judgment(&target("q", "b.json", "/p", "1"))
            .unwrap(),
        None
    );
}

#[test]
fn 位置が違えば当たらない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "r")],
    );
    assert_eq!(
        store
            .find_judgment(&target("q", "a.json", "/q", "1"))
            .unwrap(),
        None
    );
}

#[test]
fn 値が違えば当たらない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "r")],
    );
    assert_eq!(
        store
            .find_judgment(&target("q", "a.json", "/p", "2"))
            .unwrap(),
        None
    );
}

#[test]
fn 尋ねた内容が違えば当たらない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "r")],
    );
    assert_eq!(
        store
            .find_judgment(&target("q2", "a.json", "/p", "1"))
            .unwrap(),
        None
    );
}

#[test]
fn 同じ対象の判定が複数あれば_後に追記したものを返す() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "前")],
    );
    let later = judgment(base(), Verdict::Violated, "後");
    append(&mut store, "op-2", std::slice::from_ref(&later));
    assert_eq!(store.find_judgment(&base()).unwrap(), Some(later));
}

#[test]
fn 操作から_参照した判定が参照した順に引ける() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let judgments = [
        judgment(target("q", "a.json", "/b", "1"), Verdict::Verified, "b"),
        judgment(target("q", "a.json", "/a", "1"), Verdict::Violated, "a"),
    ];
    append(&mut store, "op-1", &judgments);
    assert_eq!(
        store.find_operation(&operation("op-1")).unwrap().judgments,
        judgments
    );
}

#[test]
fn 同じ対象に_a_b_a_の順で書くと_最後の_a_を返す() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let a = judgment(base(), Verdict::Verified, "a");
    let b = judgment(base(), Verdict::Violated, "b");
    append(&mut store, "op-1", std::slice::from_ref(&a));
    append(&mut store, "op-2", std::slice::from_ref(&b));
    append(&mut store, "op-3", std::slice::from_ref(&a));
    assert_eq!(store.find_judgment(&base()).unwrap(), Some(a));
}

#[test]
fn 同じ判定を2回書いても_find_は同じ判定を返し_参照が引ける() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let shared = [judgment(base(), Verdict::Verified, "r")];
    append(&mut store, "op-1", &shared);
    append(&mut store, "op-2", &shared);
    assert_eq!(
        (
            store.find_judgment(&base()).unwrap(),
            store.find_operation(&operation("op-1")).unwrap().judgments,
            store.find_operation(&operation("op-2")).unwrap().judgments,
        ),
        (Some(shared[0].clone()), shared.to_vec(), shared.to_vec())
    );
}

#[test]
fn 参照する判定が渡されなければ_何も書かれない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let referenced = [judgment(base(), Verdict::Verified, "r")];
    let validation = validation_of(
        "op-1",
        OperationKind::SemanticValidate,
        &document("a.json", b"{}"),
        vec![],
        &referenced,
    );
    let result = store.append_validation(&validation, &[], "m", AT);
    assert_eq!(
        (result.is_err(), count(&dir.raw(), "operations")),
        (true, 0)
    );
}

#[test]
fn 検証した操作は_違反と文書のハッシュと種類を読める() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let violation = Violation::new(pointer("/p"), "/type".to_owned(), "型が違う".to_owned());
    let doc = document("a.json", b"{\"p\":1}");
    let validation = validation_of(
        "op-1",
        OperationKind::Validate,
        &doc,
        vec![violation.clone()],
        &[],
    );
    store.append_validation(&validation, &[], "m", AT).unwrap();
    let stored = store.find_operation(&operation("op-1")).unwrap();
    assert_eq!(
        (
            stored.kind,
            stored.document_hash,
            stored.violations,
            stored.intent_hash
        ),
        (
            OperationKind::Validate,
            doc.hash().clone(),
            vec![violation],
            None
        )
    );
}

#[test]
fn 意図と確定と変更の1件を読める() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let changes = vec![
        Change::add(pointer("/n"), "1".to_owned()),
        Change::remove(pointer("/o"), "2".to_owned()),
        Change::replace(pointer("/p"), "3".to_owned(), "4".to_owned()),
    ];
    let written = intent("op-1", b"{}", changes.clone());
    store.write_intent(&written, AT).unwrap();
    store
        .write_confirmation(&operation("op-1"), Timestamp(5))
        .unwrap();
    let stored = store.find_operation(&operation("op-1")).unwrap();
    assert_eq!(
        (stored.intent_hash, stored.confirmed_at, stored.changes),
        (Some(written.content_hash), Some(Timestamp(5)), changes)
    );
}

#[test]
fn 無い操作を引くと_operation_not_found() {
    let dir = TestDir::new();
    let failure = dir.store().find_operation(&operation("none")).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::OperationNotFound);
}

#[test]
fn 意図の無い操作の確定は_operation_not_found() {
    let dir = TestDir::new();
    let failure = dir
        .store()
        .write_confirmation(&operation("none"), AT)
        .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::OperationNotFound);
}

#[test]
fn 同じ操作の意図を2度書くことはできない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    store
        .write_intent(&intent("op-1", b"{}", vec![]), AT)
        .unwrap();
    let failure = store
        .write_intent(&intent("op-1", b"{}", vec![]), AT)
        .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::RecordUnavailable);
}

#[test]
fn 確定のない意図は_読むときに報告される() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let written = intent("op-1", b"{}", vec![]);
    store.write_intent(&written, AT).unwrap();
    let unconfirmed = store.unconfirmed_intents().unwrap();
    assert_eq!(
        unconfirmed
            .iter()
            .map(|found| (found.id.clone(), found.content_hash.clone(), found.at))
            .collect::<Vec<_>>(),
        vec![(operation("op-1"), written.content_hash, AT)]
    );
}

#[test]
fn 確定を書いた意図は_報告されない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    store
        .write_intent(&intent("op-1", b"{}", vec![]), AT)
        .unwrap();
    store.write_confirmation(&operation("op-1"), AT).unwrap();
    assert_eq!(store.unconfirmed_intents().unwrap(), vec![]);
}

#[test]
fn 確定のない意図だけが_書いた順に報告される() {
    let dir = TestDir::new();
    let mut store = dir.store();
    for id in ["op-1", "op-2", "op-3"] {
        store
            .write_intent(&intent(id, id.as_bytes(), vec![]), AT)
            .unwrap();
    }
    store.write_confirmation(&operation("op-2"), AT).unwrap();
    let ids: Vec<String> = store
        .unconfirmed_intents()
        .unwrap()
        .iter()
        .map(|found| found.id.to_string())
        .collect();
    assert_eq!(ids, ["op-1", "op-3"]);
}

#[test]
fn 検証だけの操作は_確定のない意図に入らない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(&mut store, "op-1", &[]);
    assert_eq!(store.unconfirmed_intents().unwrap(), vec![]);
}

#[test]
fn 別の接続が書いた判定を_対象で引ける() {
    let dir = TestDir::new();
    let mut writer = dir.store();
    let reader = dir.store();
    let stored = judgment(base(), Verdict::Verified, "別の worktree");
    append(&mut writer, "op-1", std::slice::from_ref(&stored));
    assert_eq!(reader.find_judgment(&base()).unwrap(), Some(stored));
}

#[test]
fn 二つの接続が交互に書いても_互いの判定を読める() {
    let dir = TestDir::new();
    let mut first = dir.store();
    let mut second = dir.store();
    let a = judgment(target("q", "a.json", "/a", "1"), Verdict::Verified, "a");
    let b = judgment(target("q", "a.json", "/b", "1"), Verdict::Violated, "b");
    append(&mut first, "op-1", std::slice::from_ref(&a));
    append(&mut second, "op-2", std::slice::from_ref(&b));
    assert_eq!(
        (
            first.find_judgment(a.target()).unwrap(),
            first.find_judgment(b.target()).unwrap()
        ),
        (Some(a), Some(b))
    );
}

#[test]
fn 開き直しても_書いた判定が残る() {
    let dir = TestDir::new();
    let stored = judgment(base(), Verdict::Verified, "r");
    append(&mut dir.store(), "op-1", std::slice::from_ref(&stored));
    assert_eq!(dir.store().find_judgment(&base()).unwrap(), Some(stored));
}

#[test]
fn find_は_対象の列の索引を使う() {
    let dir = TestDir::new();
    let plan = dir.store().find_judgment_plan().unwrap().join("\n");
    assert!(plan.contains("judgments_by_subject"), "{plan}");
}

#[test]
fn まとめて引く問い合わせも_対象の列の索引を使う() {
    let dir = TestDir::new();
    let plan = dir.store().find_judgments_plan().unwrap().join("\n");
    assert!(plan.contains("judgments_by_subject"), "{plan}");
}

/// 問い（query）・ path ・ 位置 ・ 値を変えた対象。`count` 件で、同じ対象も混ぜる。
fn many_targets(count: usize) -> Vec<JudgmentTarget> {
    (0..count)
        .map(|index| {
            target(
                ["q", "q2", "q3"][index % 3],
                ["a.json", "b.json"][index % 2],
                &format!("/items/{}", index % 40),
                &format!("v{}", index % 7),
            )
        })
        .collect()
}

#[test]
fn まとめて引いた結果は_1件ずつ引いた結果と一致する() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let targets = many_targets(600);
    // 3 つに 1 つの対象だけ判定を書く。同じ対象は 3 回書き、最後のものが使われる。
    let mut written = 0;
    for round in 0..3 {
        let verdict = [Verdict::Verified, Verdict::Unverified, Verdict::Violated][round];
        let judgments: Vec<Judgment> = targets
            .iter()
            .step_by(3)
            .map(|target| judgment(target.clone(), verdict, &format!("round {round}")))
            .collect();
        // 同じ対象の判定は、1 回の追記に 1 つだけにする。
        let mut seen = std::collections::HashSet::new();
        let unique: Vec<Judgment> = judgments
            .into_iter()
            .filter(|judgment| seen.insert(judgment.target().clone()))
            .collect();
        written += unique.len();
        append(&mut store, &format!("op-{round}"), &unique);
    }
    assert!(written > 0);
    let refs: Vec<&JudgmentTarget> = targets.iter().collect();
    let batched = store.find_judgments(&refs).unwrap();
    let individual: Vec<(usize, Judgment)> = targets
        .iter()
        .enumerate()
        .filter_map(|(index, target)| {
            store
                .find_judgment(target)
                .unwrap()
                .map(|judgment| (index, judgment))
        })
        .collect();
    assert!(!individual.is_empty() && individual.len() < targets.len());
    assert_eq!(batched, individual);
}

#[test]
fn まとめて引くとき_記録が空なら何も返さず_対象が無ければ空を返す() {
    let dir = TestDir::new();
    let store = dir.store();
    let targets = many_targets(10);
    let refs: Vec<&JudgmentTarget> = targets.iter().collect();
    assert_eq!(store.find_judgments(&refs).unwrap(), Vec::new());
    assert_eq!(store.find_judgments(&[]).unwrap(), Vec::new());
}

#[test]
fn まとめて引くとき_同じ対象が複数あれば_後に追記したものを全部の同じ対象に返す() {
    let dir = TestDir::new();
    let mut store = dir.store();
    append(
        &mut store,
        "op-1",
        &[judgment(base(), Verdict::Verified, "前")],
    );
    let later = judgment(base(), Verdict::Violated, "後");
    append(&mut store, "op-2", std::slice::from_ref(&later));
    let first = base();
    let second = base();
    assert_eq!(
        store.find_judgments(&[&first, &second]).unwrap(),
        vec![(0, later.clone()), (1, later)]
    );
}

/// 文書の内容だけが違う検証を、`dir` の記録へ書く。
fn validate_with_content(dir: &TestDir, content: Vec<u8>) {
    let doc = Document::new(path("a.json"), content);
    let judgments = [judgment(base(), Verdict::Verified, "r")];
    let validation = validation_of("op-1", OperationKind::Validate, &doc, vec![], &judgments);
    dir.store()
        .append_validation(&validation, &judgments, "m", AT)
        .unwrap();
}

#[test]
fn 文書を大きくしても_保存した行の大きさは増えない() {
    let small = TestDir::new();
    let large = TestDir::new();
    validate_with_content(&small, vec![b'x'; 10]);
    validate_with_content(&large, vec![b'x'; 2_000_000]);
    assert_eq!(stored_bytes(&small.raw()), stored_bytes(&large.raw()));
}

#[test]
fn 文書の全文は_どの表にも入らない() {
    let dir = TestDir::new();
    let marker = "全文にだけ在る印";
    let content = format!("{{\"p\":\"{marker}\"}}");
    let doc = document("a.json", content.as_bytes());
    let judgments = [judgment(base(), Verdict::Verified, "r")];
    let validation = validation_of("op-1", OperationKind::Validate, &doc, vec![], &judgments);
    dir.store()
        .append_validation(&validation, &judgments, "m", AT)
        .unwrap();
    assert_eq!(tables_containing(&dir.raw(), marker), Vec::<String>::new());
}

#[test]
fn 壊れた記録は_record_unavailable() {
    let dir = TestDir::new();
    std::fs::write(dir.file(), vec![b'z'; 4096]).unwrap();
    let failure = RecordStore::open(&dir.file()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::RecordUnavailable);
}

#[test]
fn 開けない場所の記録は_record_unavailable() {
    let dir = TestDir::new();
    let file = dir.file().join("none").join("records.sqlite");
    let failure = RecordStore::open(&file).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::RecordUnavailable);
}

#[test]
fn 読めない版の記録は_record_unavailable() {
    let dir = TestDir::new();
    dir.raw().pragma_update(None, "user_version", 2).unwrap();
    let failure = RecordStore::open(&dir.file()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::RecordUnavailable);
}

#[test]
fn ロックで待ちきれなければ_record_locked() {
    let dir = TestDir::new();
    let mut store =
        RecordStore::open_with_busy_timeout(&dir.file(), Duration::from_millis(50)).unwrap();
    let raw = dir.raw();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    let failure = store
        .write_intent(&intent("op-1", b"{}", vec![]), AT)
        .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::RecordLocked);
}

#[test]
fn ロックが外れれば_同じ書き込みが通る() {
    let dir = TestDir::new();
    let mut store =
        RecordStore::open_with_busy_timeout(&dir.file(), Duration::from_millis(50)).unwrap();
    let raw = dir.raw();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    let _ = store.write_intent(&intent("op-1", b"{}", vec![]), AT);
    raw.execute_batch("COMMIT").unwrap();
    assert!(
        store
            .write_intent(&intent("op-1", b"{}", vec![]), AT)
            .is_ok()
    );
}

/// 操作の id の並び。
fn ids_of(operations: &[semantic_agent_schema_domain::OperationRecord]) -> Vec<String> {
    operations.iter().map(|op| op.id.to_string()).collect()
}

/// a.json の意図 op-1、b.json の検証 op-2、a.json の検証 op-3 をこの順に追記した記録。
fn three_operations(dir: &TestDir) -> RecordStore {
    let mut store = dir.store();
    store
        .write_intent(&intent("op-1", b"{}", vec![]), AT)
        .unwrap();
    let on_b = validation_of(
        "op-2",
        OperationKind::Validate,
        &document("b.json", b"{}"),
        vec![],
        &[],
    );
    store.append_validation(&on_b, &[], "m", AT).unwrap();
    append(&mut store, "op-3", &[]);
    store
}

#[test]
fn 操作の一覧は_追記した新しい順に返す() {
    let dir = TestDir::new();
    let store = three_operations(&dir);
    let listed = store.list_operations(&[], None).unwrap();
    assert_eq!(ids_of(&listed), ["op-3", "op-2", "op-1"]);
}

#[test]
fn 操作の一覧は_path_と件数で絞れる() {
    let dir = TestDir::new();
    let store = three_operations(&dir);
    let on_a = store.list_operations(&[path("a.json")], None).unwrap();
    let limited = store.list_operations(&[], Some(2)).unwrap();
    let on_b_limited = store.list_operations(&[path("b.json")], Some(5)).unwrap();
    let none = store.list_operations(&[path("c.json")], None).unwrap();
    assert_eq!(
        (
            ids_of(&on_a),
            ids_of(&limited),
            ids_of(&on_b_limited),
            none.len()
        ),
        (
            vec!["op-3".to_owned(), "op-1".to_owned()],
            vec!["op-3".to_owned(), "op-2".to_owned()],
            vec!["op-2".to_owned()],
            0
        )
    );
}

#[test]
fn 操作の一覧は_参照した判定を読み_記録は変わらない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let judgments = [judgment(base(), Verdict::Verified, "理由")];
    append(&mut store, "op-1", &judgments);
    let before = count(&dir.raw(), "operations");
    let listed = store.list_operations(&[], None).unwrap();
    assert_eq!(
        (listed[0].judgments.clone(), count(&dir.raw(), "operations")),
        (judgments.to_vec(), before)
    );
}

/// 検証だけを追記する（新しい判定は無い。`referenced` は記録に既に在る判定）。
fn append_referencing(store: &mut RecordStore, id: &str, referenced: &[Judgment]) {
    let validation = validation_of(
        id,
        OperationKind::Validate,
        &document("a.json", b"{}"),
        vec![],
        referenced,
    );
    store.append_validation(&validation, &[], "", AT).unwrap();
}

#[test]
fn 保存した判定を引き直すと_rule_の_id_が同じ() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let stored = judgment(base(), Verdict::Verified, "理由");
    append(&mut store, "op-1", std::slice::from_ref(&stored));
    // 引く側の rule の id が違っても、記録に書かれた rule の id を返す。
    let asked = JudgmentTarget::new(
        base().query_hash(),
        "別の-rule",
        path("a.json"),
        pointer("/p"),
        base().value_hash(),
    );
    let found = store.find_judgment(&asked).unwrap().unwrap();
    let referenced = store.find_operation(&operation("op-1")).unwrap().judgments;
    assert_eq!(
        (
            found.target().rule_id().to_owned(),
            referenced[0].target().rule_id().to_owned()
        ),
        ("rule-q".to_owned(), "rule-q".to_owned())
    );
}

#[test]
fn 既存の判定を参照しても_判定の行は増えず_参照の表には書かれる() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let stored = judgment(base(), Verdict::Verified, "理由");
    append(&mut store, "op-1", std::slice::from_ref(&stored));
    let before = count(&dir.raw(), "judgments");
    append_referencing(&mut store, "op-2", std::slice::from_ref(&stored));
    append_referencing(&mut store, "op-3", std::slice::from_ref(&stored));
    assert_eq!(
        (
            before,
            count(&dir.raw(), "judgments"),
            count(&dir.raw(), "operation_judgments"),
            store.find_operation(&operation("op-3")).unwrap().judgments,
        ),
        (1, 1, 3, vec![stored])
    );
}

#[test]
fn 新しく受け取った判定だけが_判定の行として増える() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let old = judgment(base(), Verdict::Verified, "古い");
    append(&mut store, "op-1", std::slice::from_ref(&old));
    let new = judgment(
        target("q2", "a.json", "/p", "1"),
        Verdict::Violated,
        "新しい",
    );
    let both = [old.clone(), new.clone()];
    let validation = validation_of(
        "op-2",
        OperationKind::SemanticValidate,
        &document("a.json", b"{}"),
        vec![],
        &both,
    );
    store
        .append_validation(&validation, std::slice::from_ref(&new), "m", AT)
        .unwrap();
    assert_eq!(
        (
            count(&dir.raw(), "judgments"),
            store.find_operation(&operation("op-2")).unwrap().judgments,
        ),
        (2, both.to_vec())
    );
}

#[test]
fn 参照する判定が記録にも渡された判定にも無ければ_拒否され_何も書かれない() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let unknown = judgment(base(), Verdict::Verified, "r");
    let validation = validation_of(
        "op-1",
        OperationKind::Validate,
        &document("a.json", b"{}"),
        vec![],
        std::slice::from_ref(&unknown),
    );
    let failure = store
        .append_validation(&validation, &[], "", AT)
        .unwrap_err();
    assert_eq!(
        (
            failure.code(),
            count(&dir.raw(), "operations"),
            count(&dir.raw(), "judgments"),
            count(&dir.raw(), "operation_judgments")
        ),
        (ErrorCode::ResponseMismatch, 0, 0, 0)
    );
}

#[test]
fn 通し番号は_1_から連続して払い出される() {
    let dir = TestDir::new();
    let mut store = dir.store();
    let issued: Vec<u64> = (0..5).map(|_| store.next_sequence().unwrap()).collect();
    assert_eq!(issued, vec![1, 2, 3, 4, 5]);
}

#[test]
fn 開き直しても_通し番号は戻らない() {
    let dir = TestDir::new();
    let first = dir.store().next_sequence().unwrap();
    let second = dir.store().next_sequence().unwrap();
    assert_eq!((first, second), (1, 2));
}

/// 二つの接続から交互に `rounds` 回ずつ払い出した番号を、払い出した順に返す。
fn issued_alternately(
    first: &mut RecordStore,
    second: &mut RecordStore,
    rounds: usize,
) -> Vec<u64> {
    (0..rounds)
        .flat_map(|_| {
            [
                first.next_sequence().unwrap(),
                second.next_sequence().unwrap(),
            ]
        })
        .collect()
}

#[test]
fn 二つの接続から交互に払い出しても_番号は重ならない() {
    let dir = TestDir::new();
    let mut first = dir.store();
    let mut second = dir.store();
    assert_eq!(
        issued_alternately(&mut first, &mut second, 4),
        vec![1, 2, 3, 4, 5, 6, 7, 8]
    );
}

/// 二つの接続を別のスレッドで同時に動かして払い出した番号のうち、重なったもの。
fn duplicated_when_concurrent(dir: &TestDir) -> Vec<u64> {
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let mut store = dir.store();
            std::thread::spawn(move || {
                (0..50)
                    .map(|_| store.next_sequence().unwrap())
                    .collect::<Vec<u64>>()
            })
        })
        .collect();
    let mut all: Vec<u64> = handles
        .into_iter()
        .flat_map(|handle| handle.join().unwrap())
        .collect();
    all.sort_unstable();
    all.windows(2)
        .filter(|pair| pair[0] == pair[1])
        .map(|pair| pair[0])
        .collect()
}

#[test]
fn 二つの接続を同時に動かしても_番号は重ならない() {
    let dir = TestDir::new();
    assert_eq!(duplicated_when_concurrent(&dir), Vec::<u64>::new());
}
