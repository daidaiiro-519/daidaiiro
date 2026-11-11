//! ユースケース history（記録の参照）。条件に合う操作を新しい順に返す。change は変更の理由と、
//! judgment は判定の理由 ・ 判定した値と一緒に返す。記録は変えない（記録のファイルが無くても作らない）。
//!
//! 補完のユースケースで、値と記録を読むだけにする。集約のコマンドも中核のユースケースも呼ばない。

use std::collections::HashSet;

use semantic_agent_schema_domain::{
    Change, ChangeOp, ContentHash, ErrorCode, Failure, Judgment, OperationId, OperationKind,
    OperationRecord, Path, Pointer,
};
use serde_json::{Value, json};

use super::timestamp::rfc3339;
use crate::events::event::Event;
use crate::ports::{Documents, Records};
use crate::use_cases::unconfirmed::unconfirmed_intent_failures;

/// 絞る条件。すべて空 ・ 無しなら、記録のすべての操作。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryQuery {
    /// 絞る path。空ならすべて。
    pub paths: Vec<Path>,
    /// 絞る instance location。空ならすべて。空でなければ、その位置の change と判定だけを返す。
    pub locations: Vec<Pointer>,
    /// 操作を 1 件指す（`update:3` ・ `judge:5` の形の操作の id）。
    pub operation: Option<OperationId>,
    /// 返す件数の上限。
    pub limit: Option<usize>,
}

/// 操作の記録の 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationEntry {
    /// 操作の id（`create:2` ・ `update:3` ・ `validate:4` ・ `judge:5`）。
    pub id: String,
    pub path: Path,
    /// 操作の時刻（UTC、RFC 3339）。
    pub at: String,
    pub schema_id: String,
    pub content_hash: ContentHash,
    pub changes: Vec<ChangeEntry>,
    pub judgments: Vec<JudgmentEntry>,
}

/// 書く操作の change 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeEntry {
    pub location: Pointer,
    pub op: ChangeOp,
    pub before: Option<String>,
    pub after: Option<String>,
    pub reason: String,
    /// 直した violated の判定の理由。
    pub fixed_reason: Option<String>,
}

/// 判定の操作が参照した judgment 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgmentEntry {
    pub rule: String,
    pub location: Pointer,
    pub verdict: &'static str,
    pub by: &'static str,
    pub reason: String,
    /// 判定した時点の内容の、その位置の値（JSON の文字列）。内容が記録に無い ・ 位置に値が無いときは無い。
    pub value: Option<String>,
}

/// 記録の無い変更。いまのファイルが、最後に記録した内容と違う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unrecorded {
    pub path: Path,
    /// いまのファイルの内容のハッシュ。
    pub content_hash: ContentHash,
    /// 最後の書く操作が記録した内容のハッシュ。
    pub recorded_hash: ContentHash,
    /// 最後の書く操作の id。
    pub operation: String,
}

fn op_text(op: ChangeOp) -> &'static str {
    match op {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    }
}

impl OperationEntry {
    pub(crate) fn to_json(&self) -> Value {
        let mut object = json!({
            "event": "operation_listed",
            "id": self.id,
            "path": self.path.as_str(),
            "at": self.at,
            "schemaId": self.schema_id,
            "contentHash": self.content_hash.as_str(),
        });
        if let Some(map) = object.as_object_mut() {
            if !self.changes.is_empty() {
                map.insert(
                    "changes".to_owned(),
                    Value::Array(self.changes.iter().map(ChangeEntry::to_json).collect()),
                );
            }
            if !self.judgments.is_empty() {
                map.insert(
                    "judgments".to_owned(),
                    Value::Array(self.judgments.iter().map(JudgmentEntry::to_json).collect()),
                );
            }
        }
        object
    }
}

impl ChangeEntry {
    fn to_json(&self) -> Value {
        let mut object = json!({
            "instanceLocation": self.location.as_str(),
            "op": op_text(self.op),
            "reason": self.reason,
        });
        if let Some(map) = object.as_object_mut() {
            if let Some(before) = &self.before {
                map.insert("before".to_owned(), json!(before));
            }
            if let Some(after) = &self.after {
                map.insert("after".to_owned(), json!(after));
            }
            if let Some(fixed) = &self.fixed_reason {
                map.insert("fixedReason".to_owned(), json!(fixed));
            }
        }
        object
    }
}

impl JudgmentEntry {
    fn to_json(&self) -> Value {
        let mut object = json!({
            "rule": self.rule,
            "instanceLocation": self.location.as_str(),
            "verdict": self.verdict,
            "by": self.by,
            "reason": self.reason,
        });
        if let (Some(map), Some(value)) = (object.as_object_mut(), &self.value) {
            map.insert("value".to_owned(), json!(value));
        }
        object
    }
}

impl Unrecorded {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "event": "unrecorded",
            "path": self.path.as_str(),
            "contentHash": self.content_hash.as_str(),
            "recordedHash": self.recorded_hash.as_str(),
            "operation": self.operation,
            "instruction": format!(
                "{} のいまの内容は、最後に記録した操作 {} の内容と違う。記録の無い変更である。扱いは Git で決める",
                self.path, self.operation
            ),
        })
    }
}

/// history の結果。
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryResult {
    /// 操作ごとの `operation_listed` と、記録の無い変更の `unrecorded`。
    pub events: Vec<Event>,
    /// 確定のない意図。書き込みの途中で止まった操作で、自動では直さない。
    pub unconfirmed: Vec<Failure>,
}

/// 操作の記録を参照する。
///
/// 事前：記録がある（ファイルが無いときは、呼び出し側が記録を開かず、何も返さずに終える）。
/// 成功：条件に合う操作が、新しい順に返る。change は変更の理由と、judgment は判定の理由 ・ 判定した値と一緒に返る。
/// 並べる操作は確定した書く操作と、検証 ・ 判定の操作。いまのファイルの内容が、最後に記録した内容と違えば、
/// 記録の無い変更として示す。条件に合う操作が無ければ、何も返さない。
/// 失敗：記録は変わらない。指した操作が無い ・ 確定していなければ `operation_not_found`。
pub fn history<D: Documents, R: Records>(
    documents: &D,
    records: &R,
    query: &HistoryQuery,
) -> Result<HistoryResult, Failure> {
    let unconfirmed = unconfirmed_intent_failures(records)?;
    let mut events = Vec::new();
    match &query.operation {
        Some(id) => {
            let operation = records.find_operation(id)?;
            if !is_recorded(&operation) {
                return Err(not_recorded(id));
            }
            let pool = judgment_pool(&records.list_operations(
                std::slice::from_ref(&operation.path),
                &[],
                None,
            )?);
            events.push(Event::OperationListed(entry_of(
                records,
                &operation,
                &[],
                &pool,
            )?));
        }
        None => {
            let all = records.list_operations(&query.paths, &[], None)?;
            let pool = judgment_pool(&all);
            let listed: Vec<&OperationRecord> = all
                .iter()
                .filter(|operation| is_recorded(operation))
                .filter(|operation| touches(operation, &query.locations))
                .take(query.limit.unwrap_or(usize::MAX))
                .collect();
            for operation in &listed {
                events.push(Event::OperationListed(entry_of(
                    records,
                    operation,
                    &query.locations,
                    &pool,
                )?));
            }
            for found in unrecorded_changes(documents, &all, &listed)? {
                events.push(Event::Unrecorded(found));
            }
        }
    }
    Ok(HistoryResult {
        events,
        unconfirmed,
    })
}

fn not_recorded(id: &OperationId) -> Failure {
    Failure::new(
        ErrorCode::OperationNotFound,
        "",
        format!("操作 {id} は、書き込みが確定していない"),
        "history で記録に在る操作を確かめる",
    )
}

/// 書く操作は、確定したものだけを記録の操作として数える。検証 ・ 判定の操作は、記録した時点で確定している。
fn is_recorded(operation: &OperationRecord) -> bool {
    match operation.kind {
        OperationKind::Create | OperationKind::Update => operation.confirmed_at.is_some(),
        OperationKind::Validate | OperationKind::Judge => true,
    }
}

/// 位置の条件に合う操作か。条件が無ければすべて。あれば、その位置の change か判定を持つ操作。
fn touches(operation: &OperationRecord, locations: &[Pointer]) -> bool {
    locations.is_empty()
        || operation
            .changes
            .iter()
            .any(|change| locations.contains(change.instance_location()))
        || operation
            .judgments
            .iter()
            .any(|judgment| locations.contains(judgment.target().instance_location()))
}

/// change が結ぶ判定を引くための、記録の判定すべて。
fn judgment_pool(operations: &[OperationRecord]) -> Vec<Judgment> {
    operations
        .iter()
        .flat_map(|operation| operation.judgments.iter().cloned())
        .collect()
}

fn operation_id_of(operation: &OperationRecord) -> String {
    operation.id.to_string()
}

fn entry_of<R: Records>(
    records: &R,
    operation: &OperationRecord,
    locations: &[Pointer],
    pool: &[Judgment],
) -> Result<OperationEntry, Failure> {
    let wanted = |location: &Pointer| locations.is_empty() || locations.contains(location);
    let changes = operation
        .changes
        .iter()
        .filter(|change| wanted(change.instance_location()))
        .map(|change| change_entry(change, pool))
        .collect();
    let content = match operation.judgments.is_empty() {
        true => None,
        false => records
            .content_of(&operation.document_hash)?
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()),
    };
    let judgments = operation
        .judgments
        .iter()
        .filter(|judgment| wanted(judgment.target().instance_location()))
        .map(|judgment| judgment_entry(judgment, content.as_ref()))
        .collect();
    Ok(OperationEntry {
        id: operation_id_of(operation),
        path: operation.path.clone(),
        at: rfc3339(operation.at),
        schema_id: operation.schema_id.clone(),
        content_hash: operation.document_hash.clone(),
        changes,
        judgments,
    })
}

fn change_entry(change: &Change, pool: &[Judgment]) -> ChangeEntry {
    ChangeEntry {
        location: change.instance_location().clone(),
        op: change.op(),
        before: change.before().map(str::to_owned),
        after: change.after().map(str::to_owned),
        reason: change.reason().as_str().to_owned(),
        fixed_reason: change
            .fixed()
            .and_then(|id| pool.iter().find(|judgment| &judgment.id() == id))
            .map(|judgment| judgment.reason().to_owned()),
    }
}

fn judgment_entry(judgment: &Judgment, content: Option<&Value>) -> JudgmentEntry {
    let location = judgment.target().instance_location();
    JudgmentEntry {
        rule: judgment.target().rule_id().to_owned(),
        location: location.clone(),
        verdict: judgment.verdict().as_str(),
        by: judgment.by().as_str(),
        reason: judgment.reason().to_owned(),
        value: content
            .and_then(|root| root.pointer(location.as_str()))
            .map(Value::to_string),
    }
}

/// 返した操作の path ごとに、いまのファイルの内容を、最後に記録した内容と比べる。
/// 最後に記録した内容は、確定した書く操作のうち最も新しいものが残した内容。書く操作が無い path は比べない。
/// ファイルが無い path も比べない。
fn unrecorded_changes<D: Documents>(
    documents: &D,
    all: &[OperationRecord],
    listed: &[&OperationRecord],
) -> Result<Vec<Unrecorded>, Failure> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut found = Vec::new();
    for operation in listed {
        if !seen.insert(operation.path.as_str()) {
            continue;
        }
        let last_write = all.iter().find(|candidate| {
            candidate.path == operation.path
                && matches!(
                    candidate.kind,
                    OperationKind::Create | OperationKind::Update
                )
                && candidate.confirmed_at.is_some()
        });
        let Some(last_write) = last_write else {
            continue;
        };
        let Some(content) = documents.read(&operation.path)? else {
            continue;
        };
        let now = ContentHash::of(&content);
        if now != last_write.document_hash {
            found.push(Unrecorded {
                path: operation.path.clone(),
                content_hash: now,
                recorded_hash: last_write.document_hash.clone(),
                operation: operation_id_of(last_write),
            });
        }
    }
    Ok(found)
}
