//! 操作の記録（Records ポートの実装）。SQLite に追記だけで保存する。
//! 開けない ・ 壊れている記録は `record_unavailable`、ロックで待ちきれなければ `record_locked`。

mod schema;

use std::collections::{HashMap, HashSet};
use std::path::Path as FsPath;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use semantic_agent_schema_application::ports::Records;
use semantic_agent_schema_domain::{
    Change, ChangeOp, ContentHash, Document, ErrorCode, Failure, IDENTITY_VERSION, JudgedBaseline,
    JudgedBy, Judgment, JudgmentId, JudgmentTarget, Operation, OperationId, OperationKind,
    OperationRecord, Path, Pointer, Reason, RulePair, Timestamp, UnconfirmedIntent, Verdict,
    Violation, WriteIntent,
};

/// ロックで待つ時間の既定。
const DEFAULT_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// SQLite の記録。接続を1つ持つ。
#[derive(Debug)]
pub struct RecordStore {
    connection: Connection,
}

impl RecordStore {
    /// `file` の記録を開く。無ければ最初の版で作る。ロックは既定の時間まで待つ。
    pub fn open(file: &FsPath) -> Result<Self, Failure> {
        Self::open_with_busy_timeout(file, DEFAULT_BUSY_TIMEOUT)
    }

    /// ファイルを作らない、空の記録（メモリ上）。記録のファイルが無いときに、読むだけのコマンドが使う。
    pub fn in_memory() -> Result<Self, Failure> {
        let mut connection =
            Connection::open_in_memory().map_err(|error| failure(&error, "開く"))?;
        prepare_connection(&mut connection)?;
        Ok(Self { connection })
    }

    /// ロックで待つ時間を指定して開く。
    pub fn open_with_busy_timeout(file: &FsPath, busy_timeout: Duration) -> Result<Self, Failure> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
        let mut connection =
            Connection::open_with_flags(file, flags).map_err(|error| failure(&error, "開く"))?;
        connection
            .busy_timeout(busy_timeout)
            .map_err(|error| failure(&error, "ロックの待ち時間を設定する"))?;
        prepare_connection(&mut connection)?;
        Ok(Self { connection })
    }
}

/// 外部キーを有効にして、版 2 を作る。
fn prepare_connection(connection: &mut Connection) -> Result<(), Failure> {
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(|error| failure(&error, "外部キーを有効にする"))?;
    connection
        .pragma_update(None, "page_size", 16384)
        .map_err(|error| failure(&error, "ページの大きさを設定する"))?;
    connection
        .pragma_update(None, "cache_size", -65536)
        .map_err(|error| failure(&error, "キャッシュの大きさを設定する"))?;
    if user_version(connection)? == 0 {
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| failure(&error, "最初の版を作る"))?;
        // 別の接続が先に作ったかもしれないので、ロックを取ってからもう一度確かめる。
        if user_version(&transaction)? == 0 {
            transaction
                .execute_batch(&schema::creation_sql())
                .map_err(|error| failure(&error, "最初の版を作る"))?;
            transaction
                .pragma_update(None, "user_version", schema::USER_VERSION)
                .map_err(|error| failure(&error, "版を書く"))?;
        }
        transaction
            .commit()
            .map_err(|error| failure(&error, "最初の版を確定する"))?;
    }
    match user_version(connection)? {
        schema::USER_VERSION => Ok(()),
        other => Err(Failure::new(
            ErrorCode::RecordUnavailable,
            "",
            format!(
                "記録の版 {other} を、この実装は読めない（読めるのは {}）",
                schema::USER_VERSION
            ),
            "git の共通ディレクトリの semantic-agent-schema/records.sqlite を消して、同じコマンドをもう一度実行する。記録は作り直される",
        )),
    }
}

/// 判定が記録に在るか。
fn judgment_exists(
    transaction: &rusqlite::Transaction<'_>,
    digest: &[u8; 32],
) -> Result<bool, Failure> {
    transaction
        .query_row(schema::JUDGMENT_EXISTS, params![digest], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
        .map_err(|error| failure(&error, "判定を確かめる"))
}

fn user_version(connection: &Connection) -> Result<i64, Failure> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| failure(&error, "版を読む"))
}

/// 記録を置く git の共通ディレクトリに書けないときの、次にすること。
/// シェルから書けない環境では、利用者が登録した MCP のツールから同じ操作をするか、止めて人に聞く。
/// 書けないまま文書を手で書くと記録が残らないので、それをしないことも示す。
pub const RECORDS_READ_ONLY: &str = "記録を置く git の共通ディレクトリ（.git/semantic-agent-schema/）に書けない。.git が読み取り専用になっている環境では、シェルから打っても記録を残せない。使えるツールの一覧に、この道具の MCP のツール（このコマンドと同じ名前の create ・ validate など）があるかを確かめ、あれば、そちらで同じ操作をやり直す。無ければ、ここで止めて、このディレクトリを書き込み可にするかを人に聞く。書けないまま文書を手で書いて代わりにしない";

/// 書けない（読み取り専用 ・ 権限が無い）ことを示す I/O のエラーか。
pub fn is_read_only(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
    )
}

/// SQLite のエラーを Failure にする。ロック中なら `record_locked`、それ以外は `record_unavailable`。
/// 読み取り専用で書けないときは、`record_unavailable` の次にすることを RECORDS_READ_ONLY にする。
fn failure(error: &rusqlite::Error, doing: &str) -> Failure {
    let code = error.sqlite_error_code();
    let locked = matches!(
        code,
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    );
    if matches!(
        code,
        Some(
            rusqlite::ErrorCode::ReadOnly
                | rusqlite::ErrorCode::PermissionDenied
                | rusqlite::ErrorCode::CannotOpen
        )
    ) {
        return Failure::new(
            ErrorCode::RecordUnavailable,
            "",
            format!("記録を{doing}ことができない（{error}）"),
            RECORDS_READ_ONLY,
        );
    }
    if locked {
        return Failure::new(
            ErrorCode::RecordLocked,
            "",
            format!("記録が別のコマンドに使われていて、{doing}ことができない（{error}）"),
            "少し待ってから、同じコマンドをもう一度実行する",
        );
    }
    unavailable(format!("記録を{doing}ことができない（{error}）"))
}

fn unavailable(message: String) -> Failure {
    Failure::new(
        ErrorCode::RecordUnavailable,
        "",
        message,
        "記録のあるディレクトリの権限と空き容量を確かめて、同じコマンドをもう一度実行する",
    )
}

fn corrupt(what: &str, value: &str) -> Failure {
    unavailable(format!("記録の {what} の値 {value:?} を読めない"))
}

fn op_name(op: ChangeOp) -> &'static str {
    match op {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    }
}

/// changes の 1 行。
struct ChangeRow {
    location: String,
    op: String,
    before: Option<String>,
    after: Option<String>,
    reason: String,
    fixed: Option<Vec<u8>>,
}

fn change_from(row: ChangeRow) -> Result<Change, Failure> {
    let ChangeRow {
        location,
        op,
        before,
        after,
        reason,
        fixed,
    } = row;
    let at = Pointer::new(&location).map_err(|_| corrupt("changes.location", &location))?;
    let reason = Reason::new(reason);
    let change = match (op.as_str(), before, after) {
        ("add", None, Some(after)) => Change::add(at, after, reason),
        ("remove", Some(before), None) => Change::remove(at, before, reason),
        ("replace", Some(before), Some(after)) => Change::replace(at, before, after, reason),
        _ => return Err(corrupt("changes.op", &op)),
    };
    match fixed {
        Some(bytes) => {
            let hash = hash_from_blob("changes.fixed_judgment_id", &bytes)?;
            let id = JudgmentId::parse(hash.as_str())
                .map_err(|_| corrupt("changes.fixed_judgment_id", hash.as_str()))?;
            Ok(change.fixing(id))
        }
        None => Ok(change),
    }
}

fn violations_to_json(violations: &[Violation]) -> String {
    let rows: Vec<[&str; 3]> = violations
        .iter()
        .map(|violation| {
            [
                violation.instance_location().as_str(),
                violation.keyword_location(),
                violation.message(),
            ]
        })
        .collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| String::from("[]"))
}

fn violations_from_json(text: &str) -> Result<Vec<Violation>, Failure> {
    let rows: Vec<[String; 3]> =
        serde_json::from_str(text).map_err(|_| corrupt("validations.violations", text))?;
    rows.into_iter()
        .map(|[instance, keyword, message]| {
            let location = Pointer::new(&instance)
                .map_err(|_| corrupt("validations.violations", &instance))?;
            Ok(Violation::new(location, keyword, message))
        })
        .collect()
}

/// 判定の 1 行（まとめて引くときに、対象ごとに覚える最後の行）。
struct StoredRow {
    seq: i64,
    rule: String,
    verdict: String,
    judged_by: String,
    reason: String,
}

/// 対象のうち、同じ (query, path) の中で判定を区別する値。
fn key_of(target: &JudgmentTarget) -> (&str, &[u8; 32], u32) {
    (
        target.instance_location().as_str(),
        target.value_digest(),
        target.version(),
    )
}

fn judgment_from(
    target: JudgmentTarget,
    verdict: &str,
    judged_by: &str,
    reason: &str,
) -> Result<Judgment, Failure> {
    let verdict = Verdict::parse(verdict).map_err(|_| corrupt("judgments.verdict", verdict))?;
    let by = JudgedBy::ALL
        .into_iter()
        .find(|by| by.as_str() == judged_by)
        .ok_or_else(|| corrupt("judgments.judged_by", judged_by))?;
    Judgment::new(target, verdict, by, reason).map_err(|_| corrupt("judgments.reason", reason))
}

/// 32 バイトを `sha256:` ＋ 16進64桁のハッシュにする。32 バイトでなければ読めない記録として扱う。
fn hash_from_blob(what: &str, bytes: &[u8]) -> Result<ContentHash, Failure> {
    let digest: [u8; 32] = bytes
        .try_into()
        .map_err(|_| corrupt(what, &format!("{}バイトの BLOB", bytes.len())))?;
    let mut text = String::from("sha256:");
    for byte in digest {
        text.push_str(&format!("{byte:02x}"));
    }
    hash_from(what, &text)
}

fn hash_from(what: &str, value: &str) -> Result<ContentHash, Failure> {
    ContentHash::parse(value).map_err(|_| corrupt(what, value))
}

fn path_from(value: &str) -> Result<Path, Failure> {
    Path::new(value).map_err(|_| corrupt("path", value))
}

fn id_from(value: &str) -> Result<OperationId, Failure> {
    OperationId::new(value).map_err(|_| corrupt("operation_id", value))
}

fn kind_from(value: &str) -> Result<OperationKind, Failure> {
    OperationKind::parse(value).ok_or_else(|| corrupt("operations.kind", value))
}

fn not_found(id: &OperationId) -> Failure {
    Failure::new(
        ErrorCode::OperationNotFound,
        "",
        format!("操作 {id} が記録に無い"),
        "history を --operation なしで実行して、記録に在る <種類>:<番号> を確かめてから、指定し直す",
    )
}

impl Records for RecordStore {
    fn next_sequence(&mut self) -> Result<u64, Failure> {
        let doing = "通し番号を払い出す";
        // 書き込みのロックを先に取る。別の接続の払い出しが終わるまで待ち、番号を重ねない。
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| failure(&error, doing))?;
        transaction
            .execute(schema::INSERT_SEQUENCE, [])
            .map_err(|error| failure(&error, doing))?;
        let sequence = transaction.last_insert_rowid();
        transaction
            .commit()
            .map_err(|error| failure(&error, doing))?;
        u64::try_from(sequence).map_err(|_| corrupt("sequences.seq", &sequence.to_string()))
    }

    fn write_intent(&mut self, intent: &WriteIntent, at: Timestamp) -> Result<(), Failure> {
        let doing = "意図を書く";
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| failure(&error, doing))?;
        let id = intent.id.as_str();
        transaction
            .execute(
                schema::INSERT_OPERATION,
                params![
                    id,
                    intent.kind.as_str(),
                    intent.path.as_str(),
                    intent.schema_id,
                    intent.concrete_hash.as_str(),
                    intent.content_hash.as_str(),
                    at.0
                ],
            )
            .map_err(|error| failure(&error, doing))?;
        transaction
            .execute(
                schema::INSERT_INTENT,
                params![id, intent.content_hash.as_str(), at.0],
            )
            .map_err(|error| failure(&error, doing))?;
        {
            let mut insert = transaction
                .prepare(schema::INSERT_CHANGE)
                .map_err(|error| failure(&error, doing))?;
            for (position, change) in intent.changes.iter().enumerate() {
                insert
                    .execute(params![
                        id,
                        position as i64,
                        change.instance_location().as_str(),
                        op_name(change.op()),
                        change.before(),
                        change.after(),
                        change.reason().as_str(),
                        change.fixed().map(JudgmentId::to_digest)
                    ])
                    .map_err(|error| failure(&error, doing))?;
            }
        }
        transaction.commit().map_err(|error| failure(&error, doing))
    }

    fn write_confirmation(&mut self, id: &OperationId, at: Timestamp) -> Result<(), Failure> {
        let doing = "確定を書く";
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| failure(&error, doing))?;
        let intent: Option<i64> = transaction
            .query_row(
                "SELECT 1 FROM intents WHERE operation_id = ?1",
                params![id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        if intent.is_none() {
            return Err(not_found(id));
        }
        transaction
            .execute(schema::INSERT_CONFIRMATION, params![id.as_str(), at.0])
            .map_err(|error| failure(&error, doing))?;
        transaction.commit().map_err(|error| failure(&error, doing))
    }

    fn append_operation(
        &mut self,
        operation: &Operation,
        judgments: &[Judgment],
        document: &Document,
        at: Timestamp,
    ) -> Result<(), Failure> {
        let doing = "検証と判定を書く";
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| failure(&error, doing))?;
        let id = operation.id().as_str();
        // 書く操作は、意図の行が操作の行を先に作っている。検証だけの操作は、ここで作る。
        transaction
            .execute(
                schema::INSERT_OPERATION_IF_ABSENT,
                params![
                    id,
                    operation.kind().as_str(),
                    operation.path().as_str(),
                    operation.schema_id(),
                    operation.concrete_hash().as_str(),
                    operation.document_hash().as_str(),
                    at.0
                ],
            )
            .map_err(|error| failure(&error, doing))?;
        let mut written: HashSet<[u8; 32]> = HashSet::with_capacity(judgments.len());
        {
            let mut insert = transaction
                .prepare(schema::INSERT_JUDGMENT)
                .map_err(|error| failure(&error, doing))?;
            for judgment in judgments {
                let target = judgment.target();
                let digest = judgment.id().to_digest();
                written.insert(digest);
                insert
                    .execute(params![
                        digest,
                        target.version(),
                        target.query_digest(),
                        target.rule_id(),
                        target.path().as_str(),
                        target.instance_location().as_str(),
                        target.value_digest(),
                        judgment.verdict().as_str(),
                        judgment.by().as_str(),
                        judgment.reason(),
                        at.0
                    ])
                    .map_err(|error| failure(&error, doing))?;
            }
        }
        transaction
            .execute(
                schema::INSERT_VALIDATION,
                params![id, violations_to_json(operation.violations())],
            )
            .map_err(|error| failure(&error, doing))?;
        transaction
            .execute(
                schema::INSERT_CONTENT_IF_ABSENT,
                params![document.hash().to_digest(), document.content()],
            )
            .map_err(|error| failure(&error, doing))?;
        {
            let mut insert = transaction
                .prepare(schema::INSERT_UNJUDGED)
                .map_err(|error| failure(&error, doing))?;
            for (position, pair) in operation.unjudged_pairs().iter().enumerate() {
                insert
                    .execute(params![
                        id,
                        position as i64,
                        pair.rule_id(),
                        pair.instance_location().as_str()
                    ])
                    .map_err(|error| failure(&error, doing))?;
            }
        }
        {
            let mut insert = transaction
                .prepare(schema::INSERT_REFERENCE)
                .map_err(|error| failure(&error, doing))?;
            for (position, judgment_id) in operation.judgments().iter().enumerate() {
                let digest = judgment_id.to_digest();
                if !written.contains(&digest) && !judgment_exists(&transaction, &digest)? {
                    return Err(Failure::new(
                        ErrorCode::ResponseMismatch,
                        operation.path().as_str(),
                        format!(
                            "検証が参照する判定 {judgment_id} が、渡された判定にも記録にも無い"
                        ),
                        "新しく受け取った判定は judgments に含めて渡し、それ以外は記録に在る判定だけを参照する",
                    ));
                }
                insert
                    .execute(params![id, position as i64, digest])
                    .map_err(|error| failure(&error, doing))?;
            }
        }
        transaction.commit().map_err(|error| failure(&error, doing))
    }

    fn find_judgment(&self, target: &JudgmentTarget) -> Result<Option<Judgment>, Failure> {
        let doing = "判定を引く";
        let row: Option<(String, String, String, String)> = self
            .connection
            .prepare(schema::FIND_JUDGMENT)
            .and_then(|mut statement| {
                statement
                    .query_row(
                        params![
                            target.query_digest(),
                            target.path().as_str(),
                            target.instance_location().as_str(),
                            target.value_digest(),
                            target.version()
                        ],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )
                    .optional()
            })
            .map_err(|error| failure(&error, doing))?;
        row.map(|(rule, verdict, judged_by, reason)| {
            // rule の id は、記録に書かれた値を読む。
            let stored = JudgmentTarget::new(
                target.query_hash(),
                &rule,
                target.path().clone(),
                target.instance_location().clone(),
                target.value_hash(),
            );
            judgment_from(stored, &verdict, &judged_by, &reason)
        })
        .transpose()
    }

    /// 判定をまとめて引く。rule の問い（query）と path ごとに、索引（judgments_by_subject）の範囲を 1 回の問い合わせで読み、
    /// 欲しい対象に合う行だけを覚える。同じ対象の行が複数あれば、後に追記した（seq が大きい）ものを使う。
    fn find_judgments(
        &self,
        targets: &[&JudgmentTarget],
    ) -> Result<Vec<(usize, Judgment)>, Failure> {
        let doing = "判定をまとめて引く";
        // (query, path) ごとの、対象の番号。
        let mut groups: HashMap<(&[u8; 32], &str), Vec<usize>> = HashMap::new();
        for (index, target) in targets.iter().enumerate() {
            groups
                .entry((target.query_digest(), target.path().as_str()))
                .or_default()
                .push(index);
        }
        let mut statement = self
            .connection
            .prepare(schema::FIND_JUDGMENTS_OF_PATH)
            .map_err(|error| failure(&error, doing))?;
        let mut found: Vec<(usize, Judgment)> = Vec::new();
        for ((query, path), indexes) in groups {
            // 欲しい (位置, 値, 版)。
            let wanted: HashSet<(&str, &[u8; 32], u32)> = indexes
                .iter()
                .map(|&index| key_of(targets[index]))
                .collect();
            // 欲しい対象に合う行のうち、seq が最後のもの。
            let mut latest: HashMap<(String, [u8; 32], u32), StoredRow> = HashMap::new();
            let mut rows = statement
                .query(params![query, path])
                .map_err(|error| failure(&error, doing))?;
            while let Some(row) = rows.next().map_err(|error| failure(&error, doing))? {
                let location = row
                    .get_ref(1)
                    .and_then(|value| value.as_str().map_err(Into::into))
                    .map_err(|error| failure(&error, doing))?;
                let value: [u8; 32] = match row
                    .get_ref(2)
                    .and_then(|value| value.as_blob().map_err(Into::into))
                    .map_err(|error| failure(&error, doing))?
                    .try_into()
                {
                    Ok(value) => value,
                    // 32 バイトでない値は、どの対象とも合わない。
                    Err(_) => continue,
                };
                let version: u32 = row.get(3).map_err(|error| failure(&error, doing))?;
                if !wanted.contains(&(location, &value, version)) {
                    continue;
                }
                let seq: i64 = row.get(0).map_err(|error| failure(&error, doing))?;
                let key = (location.to_owned(), value, version);
                if latest.get(&key).is_some_and(|kept| kept.seq > seq) {
                    continue;
                }
                latest.insert(
                    key,
                    StoredRow {
                        seq,
                        rule: row.get(4).map_err(|error| failure(&error, doing))?,
                        verdict: row.get(5).map_err(|error| failure(&error, doing))?,
                        judged_by: row.get(6).map_err(|error| failure(&error, doing))?,
                        reason: row.get(7).map_err(|error| failure(&error, doing))?,
                    },
                );
            }
            for index in indexes {
                let target = targets[index];
                let (location, value, version) = key_of(target);
                let Some(stored) = latest.get(&(location.to_owned(), *value, version)) else {
                    continue;
                };
                // rule の id は、記録に書かれた値を読む。
                let stored_target = JudgmentTarget::new(
                    target.query_hash(),
                    &stored.rule,
                    target.path().clone(),
                    target.instance_location().clone(),
                    target.value_hash(),
                );
                found.push((
                    index,
                    judgment_from(
                        stored_target,
                        &stored.verdict,
                        &stored.judged_by,
                        &stored.reason,
                    )?,
                ));
            }
        }
        found.sort_by_key(|(index, _)| *index);
        Ok(found)
    }

    fn find_operation(&self, id: &OperationId) -> Result<OperationRecord, Failure> {
        let doing = "操作を読む";
        let connection = &self.connection;
        let head: Option<(String, String, String, String, String, i64)> = connection
            .query_row(
                "SELECT kind, path, schema_id, concrete_hash, document_hash, at FROM operations WHERE id = ?1",
                params![id.as_str()],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        let Some((kind, path, schema_id, concrete_hash, document_hash, at)) = head else {
            return Err(not_found(id));
        };
        let intent_hash: Option<String> = connection
            .query_row(
                "SELECT content_hash FROM intents WHERE operation_id = ?1",
                params![id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        let confirmed_at: Option<i64> = connection
            .query_row(
                "SELECT at FROM confirmations WHERE operation_id = ?1",
                params![id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        let violations: Option<String> = connection
            .query_row(
                "SELECT violations FROM validations WHERE operation_id = ?1",
                params![id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        Ok(OperationRecord {
            id: id.clone(),
            kind: kind_from(&kind)?,
            path: path_from(&path)?,
            schema_id,
            concrete_hash: hash_from("operations.concrete_hash", &concrete_hash)?,
            document_hash: hash_from("operations.document_hash", &document_hash)?,
            at: Timestamp(at),
            intent_hash: intent_hash
                .map(|hash| hash_from("intents.content_hash", &hash))
                .transpose()?,
            confirmed_at: confirmed_at.map(Timestamp),
            changes: self.changes_of(id)?,
            violations: violations
                .map(|text| violations_from_json(&text))
                .transpose()?
                .unwrap_or_default(),
            judgments: self.judgments_of(id)?,
            unjudged: self.unjudged_of(id)?,
        })
    }

    fn list_operations(
        &self,
        paths: &[Path],
        locations: &[Pointer],
        limit: Option<usize>,
    ) -> Result<Vec<OperationRecord>, Failure> {
        let doing = "操作の一覧を読む";
        let mut conditions: Vec<String> = Vec::new();
        if !paths.is_empty() {
            let marks = vec!["?"; paths.len()].join(", ");
            conditions.push(format!("o.path IN ({marks})"));
        }
        if !locations.is_empty() {
            let marks = vec!["?"; locations.len()].join(", ");
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM changes c WHERE c.operation_id = o.id AND c.location IN ({marks}))"
            ));
        }
        let mut sql = String::from("SELECT o.id FROM operations o");
        if !conditions.is_empty() {
            sql.push_str(&format!(" WHERE {}", conditions.join(" AND ")));
        }
        // 追記した順に rowid が増えるので、新しい順は rowid の降順である。
        sql.push_str(" ORDER BY o.rowid DESC");
        if let Some(limit) = limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|error| failure(&error, doing))?;
        let parameters = paths
            .iter()
            .map(Path::as_str)
            .chain(locations.iter().map(Pointer::as_str));
        let rows = statement
            .query_map(rusqlite::params_from_iter(parameters), |row| {
                row.get::<_, String>(0)
            })
            .map_err(|error| failure(&error, doing))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(id_from(&row.map_err(|error| failure(&error, doing))?)?);
        }
        ids.iter().map(|id| self.find_operation(id)).collect()
    }

    fn latest_judgments(
        &self,
        path: &Path,
        locations: &[Pointer],
    ) -> Result<Vec<Judgment>, Failure> {
        let doing = "位置ごとの最新の判定を読む";
        let mut statement = self
            .connection
            .prepare(schema::LATEST_JUDGMENT_AT)
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for location in locations {
            if !seen.insert(location.as_str()) {
                continue;
            }
            let row = statement
                .query_row(params![path.as_str(), location.as_str()], judgment_row)
                .optional()
                .map_err(|error| failure(&error, doing))?;
            if let Some(row) = row {
                found.push(judgment_of_row(row)?);
            }
        }
        Ok(found)
    }

    fn last_change_reason(
        &self,
        path: &Path,
        location: &Pointer,
    ) -> Result<Option<Reason>, Failure> {
        let doing = "位置の最後の理由を読む";
        self.connection
            .query_row(
                schema::LAST_CHANGE_REASON,
                params![path.as_str(), location.as_str()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|found| found.map(Reason::new))
            .map_err(|error| failure(&error, doing))
    }

    fn operation_setting(
        &self,
        path: &Path,
        hash: &ContentHash,
    ) -> Result<Option<OperationRecord>, Failure> {
        let doing = "内容にした操作を読む";
        let id: Option<String> = self
            .connection
            .query_row(
                schema::OPERATION_SETTING,
                params![path.as_str(), hash.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        id.map(|id| self.find_operation(&id_from(&id)?)).transpose()
    }

    fn last_judged(&self, path: &Path) -> Result<Option<JudgedBaseline>, Failure> {
        let doing = "直前の判定を読む";
        let id: Option<String> = self
            .connection
            .query_row(schema::LAST_JUDGED, params![path.as_str()], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|error| failure(&error, doing))?;
        let Some(id) = id else {
            return Ok(None);
        };
        let operation = self.find_operation(&id_from(&id)?)?;
        let content: Option<Vec<u8>> = self
            .connection
            .query_row(
                schema::CONTENT_OF,
                params![operation.document_hash.to_digest()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(&error, doing))?;
        Ok(Some(JudgedBaseline {
            operation,
            content: content.unwrap_or_default(),
        }))
    }

    fn judgments_of_concrete(&self, concrete: &ContentHash) -> Result<Vec<Judgment>, Failure> {
        let doing = "Concrete の判定を読む";
        let mut statement = self
            .connection
            .prepare(schema::JUDGMENTS_OF_CONCRETE)
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params![concrete.as_str()], judgment_row)
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        for row in rows {
            found.push(judgment_of_row(
                row.map_err(|error| failure(&error, doing))?,
            )?);
        }
        Ok(found)
    }

    fn content_of(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, Failure> {
        let doing = "判定した時点の内容を読む";
        self.connection
            .query_row(schema::CONTENT_OF, params![hash.to_digest()], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|error| failure(&error, doing))
    }

    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure> {
        let doing = "確定のない意図を読む";
        let mut statement = self
            .connection
            .prepare(
                "SELECT o.id, o.kind, o.path, i.content_hash, i.at \
                 FROM intents i JOIN operations o ON o.id = i.operation_id \
                 WHERE NOT EXISTS (SELECT 1 FROM confirmations c WHERE c.operation_id = i.operation_id) \
                 ORDER BY i.rowid",
            )
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        for row in rows {
            let (id, kind, path, content_hash, at) = row.map_err(|error| failure(&error, doing))?;
            found.push(UnconfirmedIntent {
                id: id_from(&id)?,
                kind: kind_from(&kind)?,
                path: path_from(&path)?,
                content_hash: hash_from("intents.content_hash", &content_hash)?,
                at: Timestamp(at),
            });
        }
        Ok(found)
    }
}

impl RecordStore {
    /// 検査用：Find の実行計画（`EXPLAIN QUERY PLAN` の出力の detail を行ごとに）。
    /// 索引が使われることを、時間でなく計画で確かめるために公開する。
    pub fn find_judgment_plan(&self) -> Result<Vec<String>, Failure> {
        let doing = "実行計画を読む";
        let sql = format!("EXPLAIN QUERY PLAN {}", schema::FIND_JUDGMENT);
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params!["q", "p", "l", "v", IDENTITY_VERSION], |row| {
                row.get::<_, String>(3)
            })
            .map_err(|error| failure(&error, doing))?;
        rows.map(|row| row.map_err(|error| failure(&error, doing)))
            .collect()
    }

    /// 検査用：まとめて引く問い合わせの実行計画。索引が使われることを、時間でなく計画で確かめるために公開する。
    pub fn find_judgments_plan(&self) -> Result<Vec<String>, Failure> {
        let doing = "実行計画を読む";
        let sql = format!("EXPLAIN QUERY PLAN {}", schema::FIND_JUDGMENTS_OF_PATH);
        let mut statement = self
            .connection
            .prepare(&sql)
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params!["q", "p"], |row| row.get::<_, String>(3))
            .map_err(|error| failure(&error, doing))?;
        rows.map(|row| row.map_err(|error| failure(&error, doing)))
            .collect()
    }

    fn changes_of(&self, id: &OperationId) -> Result<Vec<Change>, Failure> {
        let doing = "変更を読む";
        let mut statement = self
            .connection
            .prepare(
                "SELECT location, op, before, after, reason, fixed_judgment_id FROM changes \
                 WHERE operation_id = ?1 ORDER BY position",
            )
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params![id.as_str()], |row| {
                Ok(ChangeRow {
                    location: row.get(0)?,
                    op: row.get(1)?,
                    before: row.get(2)?,
                    after: row.get(3)?,
                    reason: row.get(4)?,
                    fixed: row.get(5)?,
                })
            })
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        for row in rows {
            found.push(change_from(row.map_err(|error| failure(&error, doing))?)?);
        }
        Ok(found)
    }

    /// 操作が参照した判定を、参照した順に引く。
    fn judgments_of(&self, id: &OperationId) -> Result<Vec<Judgment>, Failure> {
        let doing = "参照した判定を読む";
        let mut statement = self
            .connection
            .prepare(
                "SELECT j.version, j.query, j.rule, j.path, j.location, j.value, j.verdict, j.judged_by, j.reason \
                 FROM operation_judgments r JOIN judgments j ON j.id = r.judgment_id \
                 WHERE r.operation_id = ?1 GROUP BY r.position ORDER BY r.position",
            )
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params![id.as_str()], judgment_row)
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        for row in rows {
            found.push(judgment_of_row(
                row.map_err(|error| failure(&error, doing))?,
            )?);
        }
        Ok(found)
    }

    /// 検証が、判定を受け取っていなかった変更点の組。並び順に引く。
    fn unjudged_of(&self, id: &OperationId) -> Result<Vec<RulePair>, Failure> {
        let doing = "判定を受け取っていない組を読む";
        let mut statement = self
            .connection
            .prepare(
                "SELECT rule, location FROM unjudged_pairs WHERE operation_id = ?1 ORDER BY position",
            )
            .map_err(|error| failure(&error, doing))?;
        let rows = statement
            .query_map(params![id.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|error| failure(&error, doing))?;
        let mut found = Vec::new();
        for row in rows {
            let (rule, location) = row.map_err(|error| failure(&error, doing))?;
            let at = Pointer::new(&location)
                .map_err(|_| corrupt("unjudged_pairs.location", &location))?;
            found.push(RulePair::new(rule, at));
        }
        Ok(found)
    }
}

/// judgments の 1 行（対象の列と、判定の中身）。
struct JudgmentRow {
    version: u32,
    query: Vec<u8>,
    rule: String,
    path: String,
    location: String,
    value: Vec<u8>,
    verdict: String,
    judged_by: String,
    reason: String,
}

/// `version, query, rule, path, location, value, verdict, judged_by, reason` の順の行を読む。
fn judgment_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<JudgmentRow> {
    Ok(JudgmentRow {
        version: row.get(0)?,
        query: row.get(1)?,
        rule: row.get(2)?,
        path: row.get(3)?,
        location: row.get(4)?,
        value: row.get(5)?,
        verdict: row.get(6)?,
        judged_by: row.get(7)?,
        reason: row.get(8)?,
    })
}

fn judgment_of_row(row: JudgmentRow) -> Result<Judgment, Failure> {
    if row.version != IDENTITY_VERSION {
        return Err(corrupt("judgments.version", &row.version.to_string()));
    }
    let target = JudgmentTarget::new(
        hash_from_blob("judgments.query", &row.query)?,
        &row.rule,
        path_from(&row.path)?,
        Pointer::new(&row.location).map_err(|_| corrupt("judgments.location", &row.location))?,
        hash_from_blob("judgments.value", &row.value)?,
    );
    judgment_from(target, &row.verdict, &row.judged_by, &row.reason)
}
