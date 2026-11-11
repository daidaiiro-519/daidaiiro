//! ユースケース log（記録の参照）。操作の記録と、その操作が参照した判定を返す。記録は変わらない。

use semantic_agent_schema_domain::{
    Change, ChangeOp, ContentHash, ErrorCode, Failure, Judgment, OperationId, OperationKind,
    OperationRecord, Path, Timestamp,
};
use serde_json::{Value, json};

use crate::events::event::Event;
use crate::ports::Records;
use crate::use_cases::unconfirmed::unconfirmed_intent_failures;

/// 何を見るか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogQuery {
    /// 操作を新しい順に一覧する。`paths` が空ならすべて、`limit` が無ければ件数を絞らない。
    List {
        paths: Vec<Path>,
        limit: Option<usize>,
    },
    /// 操作 1 件を、変更か判定と一緒に返す。
    ById(OperationId),
}

/// 1 件を指したときの詳細。書く操作は変更、検証は参照した判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationDetail {
    Changes(Vec<Change>),
    Judgments(Vec<Judgment>),
}

/// 操作の記録の 1 件（listed）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedOperation {
    /// 操作のコマンド（create ・ update ・ validate）。
    pub command: &'static str,
    /// 操作の通し番号。
    pub sequence: u64,
    pub path: Path,
    /// 操作の時刻（UTC、RFC 3339）。
    pub at: String,
    pub content_hash: ContentHash,
    /// 検証の記録の種類（validated ・ judged）。書く操作には無い。
    pub validation: Option<&'static str>,
    /// 従うスキーマの `$id`。1 件を指したときだけ持つ。
    pub schema_id: Option<String>,
    /// 1 件を指したときだけ持つ。
    pub detail: Option<OperationDetail>,
}

impl ListedOperation {
    pub(crate) fn to_json(&self) -> Value {
        let mut object = json!({
            "event": "listed",
            "command": self.command,
            "id": self.sequence,
            "path": self.path.as_str(),
            "at": self.at,
            "contentHash": self.content_hash.as_str(),
        });
        if let Some(map) = object.as_object_mut() {
            if let Some(validation) = self.validation {
                map.insert("validation".to_owned(), json!(validation));
            }
            if let Some(schema_id) = &self.schema_id {
                map.insert("schemaId".to_owned(), json!(schema_id));
            }
            match &self.detail {
                Some(OperationDetail::Changes(changes)) => {
                    let rows: Vec<Value> = changes.iter().map(change_json).collect();
                    map.insert("changes".to_owned(), Value::Array(rows));
                }
                Some(OperationDetail::Judgments(judgments)) => {
                    let rows: Vec<Value> = judgments.iter().map(judgment_json).collect();
                    map.insert("judgments".to_owned(), Value::Array(rows));
                }
                None => {}
            }
        }
        object
    }
}

fn change_json(change: &Change) -> Value {
    let op = match change.op() {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    };
    let mut object = json!({"instanceLocation": change.instance_location().as_str(), "op": op});
    if let Some(map) = object.as_object_mut() {
        if let Some(before) = change.before() {
            map.insert("before".to_owned(), json!(before));
        }
        if let Some(after) = change.after() {
            map.insert("after".to_owned(), json!(after));
        }
    }
    object
}

fn judgment_json(judgment: &Judgment) -> Value {
    json!({
        "rule": judgment.target().rule_id(),
        "instanceLocation": judgment.target().instance_location().as_str(),
        "verdict": judgment.verdict().as_str(),
        "by": judgment.by().as_str(),
        "reason": judgment.reason(),
    })
}

/// log の結果。
#[derive(Debug, Clone, PartialEq)]
pub struct LogResult {
    /// 操作ごとの listed。
    pub events: Vec<Event>,
    /// 確定のない意図。書き込みの途中で止まった操作で、自動では直さない。
    pub unconfirmed: Vec<Failure>,
}

/// 操作の記録を参照する。
///
/// 事前：記録がある。無ければ一覧は空で返る。
/// 成功：操作の記録と、その操作が参照した判定が返る。判定は、操作が参照した時点のものを引いて返す。
/// 後から同じ対象の判定が追記されても、過去の操作の判定は変わらない。確定のない意図があれば一緒に返す。
/// 失敗：記録は変わらない。指した操作が無ければ `operation_not_found`。
pub fn log<R: Records>(records: &R, query: LogQuery) -> Result<LogResult, Failure> {
    let events = match query {
        LogQuery::List { paths, limit } => records
            .list_operations(&paths, &[], limit)?
            .iter()
            .map(|operation| listed(operation, false).map(Event::Listed))
            .collect::<Result<Vec<Event>, Failure>>()?,
        LogQuery::ById(id) => {
            let operation = find_listed(records, &id)?;
            vec![Event::Listed(listed(&operation, true)?)]
        }
    };
    Ok(LogResult {
        events,
        unconfirmed: unconfirmed_intent_failures(records)?,
    })
}

/// listed の `<command>:<id>` で操作を引く。listed は意味的な検証も command `validate` で返す。
/// 通し番号は全操作で通しなので、`validate:<番号>` が無ければ、同じ番号の意味的な検証を引く。
fn find_listed<R: Records>(records: &R, id: &OperationId) -> Result<OperationRecord, Failure> {
    records.find_operation(id).or_else(|failure| {
        let judged = id.as_str().strip_prefix("validate:").and_then(|number| {
            OperationId::new(&format!(
                "{}:{number}",
                OperationKind::SemanticValidate.as_str()
            ))
            .ok()
        });
        match judged {
            Some(judged) if failure.code() == ErrorCode::OperationNotFound => {
                records.find_operation(&judged).map_err(|_| failure)
            }
            _ => Err(failure),
        }
    })
}

fn listed(operation: &OperationRecord, with_detail: bool) -> Result<ListedOperation, Failure> {
    let (command, validation) = match operation.kind {
        OperationKind::Create => ("create", None),
        OperationKind::Update => ("update", None),
        OperationKind::Validate => ("validate", Some("validated")),
        OperationKind::SemanticValidate => ("validate", Some("judged")),
    };
    let detail = with_detail.then(|| match validation {
        Some(_) => OperationDetail::Judgments(operation.judgments.clone()),
        None => OperationDetail::Changes(operation.changes.clone()),
    });
    Ok(ListedOperation {
        command,
        sequence: sequence_of(&operation.id)?,
        path: operation.path.clone(),
        at: rfc3339(operation.at),
        content_hash: operation.document_hash.clone(),
        validation,
        schema_id: with_detail.then(|| operation.schema_id.clone()),
        detail,
    })
}

/// 操作の id `<種類>:<通し番号>` の通し番号。
fn sequence_of(id: &OperationId) -> Result<u64, Failure> {
    id.as_str()
        .rsplit_once(':')
        .and_then(|(_, number)| number.parse::<u64>().ok())
        .filter(|number| *number >= 1)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::RecordUnavailable,
                "",
                format!("記録の操作の id {id} が <種類>:<通し番号> の形でない"),
                "記録のあるディレクトリを確かめて、同じコマンドをもう一度実行する",
            )
        })
}

/// UNIX 時刻（秒）を RFC 3339 の UTC（`2023-11-14T22:13:20Z`）にする。暦は 1970-01-01 からの日数で求める。
fn rfc3339(at: Timestamp) -> String {
    let seconds = at.0;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 秒を_rfc_3339_の_utc_にする() {
        let cases = [
            (0, "1970-01-01T00:00:00Z"),
            (1_700_000_000, "2023-11-14T22:13:20Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (4_102_444_799, "2099-12-31T23:59:59Z"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .map(|(seconds, _)| rfc3339(Timestamp(*seconds)))
            .zip(cases.iter().map(|(_, expected)| *expected))
            .filter(|(actual, expected)| actual != expected)
            .map(|(actual, expected)| format!("{actual} != {expected}"))
            .collect();
        assert_eq!(wrong, Vec::<String>::new());
    }
}
