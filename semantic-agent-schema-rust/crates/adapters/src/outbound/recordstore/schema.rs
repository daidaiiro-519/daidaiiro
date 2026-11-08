//! 記録の SQL。最初の版（`PRAGMA user_version = 1`）。移行は持たない。

/// この実装が作る・読む記録の版。
pub(super) const USER_VERSION: i64 = 1;

/// 追記専用にする表。どの表にも、更新と削除を拒否する trigger を張る。
pub(super) const TABLES: [&str; 8] = [
    "sequences",
    "operations",
    "intents",
    "confirmations",
    "changes",
    "judgments",
    "operation_judgments",
    "validations",
];

/// 表と索引。件数の多い judgments と operation_judgments のハッシュは、32 バイトの BLOB で持つ。
const TABLE_SQL: &str = "
CREATE TABLE sequences (
    seq INTEGER PRIMARY KEY
);
CREATE TABLE operations (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL,
    path          TEXT NOT NULL,
    schema_id     TEXT NOT NULL,
    document_hash TEXT NOT NULL,
    at            INTEGER NOT NULL
);
CREATE TABLE intents (
    operation_id TEXT PRIMARY KEY REFERENCES operations(id),
    content_hash TEXT NOT NULL,
    at           INTEGER NOT NULL
);
CREATE TABLE confirmations (
    operation_id TEXT PRIMARY KEY REFERENCES intents(operation_id),
    at           INTEGER NOT NULL
);
CREATE TABLE changes (
    operation_id TEXT NOT NULL REFERENCES operations(id),
    position     INTEGER NOT NULL,
    location     TEXT NOT NULL,
    op           TEXT NOT NULL,
    before       TEXT,
    after        TEXT,
    PRIMARY KEY (operation_id, position)
);
CREATE TABLE judgments (
    seq        INTEGER PRIMARY KEY,
    id         BLOB NOT NULL,
    version    INTEGER NOT NULL,
    query      BLOB NOT NULL,
    rule       TEXT NOT NULL,
    path       TEXT NOT NULL,
    location   TEXT NOT NULL,
    value      BLOB NOT NULL,
    verdict    TEXT NOT NULL,
    judged_by  TEXT NOT NULL,
    reason     TEXT NOT NULL,
    model      TEXT NOT NULL,
    at         INTEGER NOT NULL
);
CREATE INDEX judgments_by_subject ON judgments (query, path, location, value, version);
CREATE TABLE operation_judgments (
    operation_id TEXT NOT NULL REFERENCES operations(id),
    position     INTEGER NOT NULL,
    judgment_id  BLOB NOT NULL,
    PRIMARY KEY (operation_id, position)
);
CREATE TABLE validations (
    operation_id TEXT PRIMARY KEY REFERENCES operations(id),
    violations   TEXT NOT NULL
);
";

/// 最初の版の全文（表 ・ 索引 ・ trigger）。
pub(super) fn creation_sql() -> String {
    let mut sql = String::from(TABLE_SQL);
    for table in TABLES {
        for (event, name) in [("UPDATE", "更新"), ("DELETE", "削除")] {
            sql.push_str(&format!(
                "CREATE TRIGGER {table}_no_{lower} BEFORE {event} ON {table} \
                 BEGIN SELECT RAISE(ABORT, '記録は追記だけである（{table} の{name}）'); END;\n",
                lower = event.to_lowercase(),
            ));
        }
    }
    sql
}

/// 通し番号を払い出す。行を 1 つ追記し、その rowid（それまでの最大 + 1）が番号になる。行は消さないので、番号は戻らない。
pub(super) const INSERT_SEQUENCE: &str = "INSERT INTO sequences DEFAULT VALUES";

pub(super) const INSERT_OPERATION: &str = "INSERT INTO operations (id, kind, path, schema_id, document_hash, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
pub(super) const INSERT_OPERATION_IF_ABSENT: &str = "INSERT OR IGNORE INTO operations (id, kind, path, schema_id, document_hash, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
pub(super) const INSERT_INTENT: &str =
    "INSERT INTO intents (operation_id, content_hash, at) VALUES (?1, ?2, ?3)";
pub(super) const INSERT_CONFIRMATION: &str =
    "INSERT INTO confirmations (operation_id, at) VALUES (?1, ?2)";
pub(super) const INSERT_CHANGE: &str = "INSERT INTO changes \
    (operation_id, position, location, op, before, after) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
pub(super) const INSERT_JUDGMENT: &str = "INSERT INTO judgments \
    (id, version, query, rule, path, location, value, verdict, judged_by, reason, model, at) \
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)";
pub(super) const INSERT_REFERENCE: &str =
    "INSERT INTO operation_judgments (operation_id, position, judgment_id) VALUES (?1, ?2, ?3)";
pub(super) const INSERT_VALIDATION: &str =
    "INSERT INTO validations (operation_id, violations) VALUES (?1, ?2)";

/// 判定を対象で引く。対象の列の索引（judgments_by_subject）で引き、後に追記したものを使う。
pub(super) const FIND_JUDGMENT: &str = "SELECT rule, verdict, judged_by, reason FROM judgments \
    WHERE query = ?1 AND path = ?2 AND location = ?3 AND value = ?4 AND version = ?5 \
    ORDER BY seq DESC LIMIT 1";

/// ある問い（query）と path の判定を、まとめて引く。対象の列の索引（judgments_by_subject）の先頭 2 列で範囲を引く。
/// 同じ対象の判定のうち、どれを使うかは seq で呼び出し側が決める。
pub(super) const FIND_JUDGMENTS_OF_PATH: &str = "SELECT seq, location, value, version, rule, verdict, judged_by, reason FROM judgments \
    WHERE query = ?1 AND path = ?2";

/// 既存の判定を id で引くための索引。既存の判定を参照する検証を初めて書くときに作る
/// （新しい判定だけを大量に書く間は、索引の更新の費用を払わない）。
pub(super) const CREATE_JUDGMENT_ID_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS judgments_by_id ON judgments (id)";

/// 判定の id で、判定が記録に在るかを確かめる。
pub(super) const JUDGMENT_EXISTS: &str = "SELECT 1 FROM judgments WHERE id = ?1 LIMIT 1";
