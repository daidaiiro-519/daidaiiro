//! イベント。コマンドが返す JSON の 1 行で、ユースケースで起きたことの過去形。
//! 形は published-language/event.schema.json が決める。ここには、全ユースケースのイベントを置く。

use semantic_agent_schema_domain::{ContentHash, Failure, Path};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};

use crate::events::prompt::GenerationPrompt;
use crate::use_cases::history::{OperationEntry, Reviewed, Unrecorded};
use crate::use_cases::rendering::Rendered;
use crate::use_cases::search::{ListedOperation, SearchPrompt, SearchResult};
use crate::use_cases::validation_report::{ReportEvent, ReportKind, ValidationReport};

/// 判定の数。verdict ごとに数え、判定が無い組は `unjudged` に数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerdictCounts {
    pub verified: u64,
    pub violated: u64,
    pub unverified: u64,
    pub unjudged: u64,
}

impl VerdictCounts {
    pub(crate) fn to_json(self) -> Value {
        json!({
            "verified": self.verified,
            "violated": self.violated,
            "unverified": self.unverified,
            "not-judged": self.unjudged,
        })
    }
}

/// キーは名前の順に並べる。
impl Serialize for VerdictCounts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(4))?;
        map.serialize_entry("not-judged", &self.unjudged)?;
        map.serialize_entry("unverified", &self.unverified)?;
        map.serialize_entry("verified", &self.verified)?;
        map.serialize_entry("violated", &self.violated)?;
        map.end()
    }
}

/// 文書を書いた結果（created と updated が持つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteResult {
    /// 操作の通し番号。操作の id は `<種類>:<通し番号>`。
    pub sequence: u64,
    pub path: Path,
    /// 文書の `$schema`。
    pub schema_id: String,
    /// 書いたあとの内容のハッシュ。
    pub content_hash: ContentHash,
    /// 次にすることのコマンド行。判定を求める組があって judgment_requested が続くときは無い
    /// （続く judgment_requested の text が次にすることを持つ）。
    pub next: Option<String>,
    /// 判定の prompt が続くときの案内。続く judgment_requested の next を実行するよう伝える。続かないときは無い。
    pub instruction: Option<String>,
}

impl WriteResult {
    fn to_json(&self, event: &str) -> Value {
        let mut object = json!({
            "event": event,
            "id": self.sequence,
            "path": self.path.as_str(),
            "schemaId": self.schema_id,
            "contentHash": self.content_hash.as_str(),
        });
        if let Some(instruction) = &self.instruction {
            object["instruction"] = json!(instruction);
        }
        if let Some(next) = &self.next {
            object["next"] = json!(next);
        }
        object
    }
}

/// 拒否。失敗（Failure）と、AI が従う直し方の文（instruction）と、次にするコマンド行。
/// 失敗から作るのは、`Rejection::new`（instruction は呼び出し側が決める）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub failure: Failure,
    pub instruction: String,
    pub next: String,
}

impl Rejection {
    pub fn new(failure: Failure, instruction: String, next: String) -> Self {
        Self {
            failure,
            instruction,
            next,
        }
    }

    fn to_json(&self) -> Value {
        let mut event = json!({
            "event": "rejected",
            "code": self.failure.code().as_str(),
            "message": self.failure.message(),
            "instruction": self.instruction,
            "next": self.next,
        });
        if let Some(location) = self.failure.instance_location() {
            event["instanceLocation"] = json!(location.as_str());
        }
        if let Some(location) = self.failure.keyword_location() {
            event["absoluteKeywordLocation"] = json!(location);
        }
        if let Some(line) = self.failure.line() {
            event["line"] = json!(line);
        }
        event
    }
}

/// イベント。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 作成の prompt を返した。
    GenerationRequested(GenerationPrompt),
    /// 生成の依頼を返した。中身は、AI が読む Markdown の文字列。
    Described(String),
    /// 更新の依頼を返した。中身は、AI が読む Markdown の文字列。
    UpdateRequested(String),
    /// 改善の依頼を返した。中身は、AI が読む Markdown の文字列。
    ImprovementRequested(String),
    /// 改善するものが無い。`instruction` は、集めたものが無いことと、集めなかった文書（あれば）を伝える文。
    NothingToImprove {
        schema_id: String,
        instruction: String,
    },
    /// 文書を作った。
    Created(WriteResult),
    /// 文書を更新した。
    Updated(WriteResult),
    /// 判定を求める組があるので、判定の依頼を返した。`text` は、AI が読む Markdown の文字列。
    JudgmentRequested { text: String, counts: VerdictCounts },
    /// 検証した。機械的な検証の結果と、網羅の状況。
    Validated(ValidationReport),
    /// 判定の response を受け取って記録した。
    Judged(ValidationReport),
    /// 問いで探す prompt を返した。
    SearchRequested(SearchPrompt),
    /// 範囲の中を探して、見つけた位置を返した。
    Found(SearchResult),
    /// 操作の記録の 1 件を返した。
    Listed(ListedOperation),
    /// インスタンス 1 つを HTML にして書き出した。
    Rendered(Rendered),
    /// 操作の記録の 1 件を、change か判定と一緒に返した（history）。
    OperationListed(OperationEntry),
    /// いまのファイルが最後に記録した内容と違うことを返した（history）。
    Unrecorded(Unrecorded),
    /// 文書 1 つの変更の確認を HTML にして書き出した（review）。
    Reviewed(Reviewed),
    /// 拒否した。
    Rejected(Rejection),
}

impl Event {
    /// 検証と意味的な検証の結果なら、書き出し用の形で返す。判定の一覧が大きいので、値の木にせず書き出すために使う。
    pub fn as_report(&self) -> Option<ReportEvent<'_>> {
        match self {
            Event::Validated(report) => Some(report.as_event(ReportKind::Validated)),
            Event::Judged(report) => Some(report.as_event(ReportKind::Judged)),
            _ => None,
        }
    }

    /// 終了コード 1 にする違反があるか。結果の報告（validated ・ judged）で、violated の件数が 1 以上のときだけ true。
    /// 判定の依頼（judgment_requested）は結果の報告ではないので、violated の件数を持っていても数えない。
    pub fn reports_violation(&self) -> bool {
        match self {
            Event::Validated(report) | Event::Judged(report) => report.counts.violated > 0,
            _ => false,
        }
    }

    /// event.schema.json に通る JSON の値にする。
    pub fn to_json(&self) -> Value {
        match self {
            Event::GenerationRequested(prompt) => {
                json!({"event": "generation_requested", "prompt": prompt.to_json()})
            }
            Event::Described(text) => json!({"event": "described", "text": text}),
            Event::UpdateRequested(text) => {
                json!({"event": "update_requested", "text": text})
            }
            Event::ImprovementRequested(text) => {
                json!({"event": "improvement_requested", "text": text})
            }
            Event::NothingToImprove {
                schema_id,
                instruction,
            } => json!({
                "event": "nothing_to_improve",
                "schemaId": schema_id,
                "instruction": instruction,
            }),
            Event::Created(written) => written.to_json("created"),
            Event::Updated(written) => written.to_json("updated"),
            Event::JudgmentRequested { text, counts } => json!({
                "event": "judgment_requested",
                "text": text,
                "counts": counts.to_json(),
            }),
            Event::Validated(report) => report.to_json(ReportKind::Validated),
            Event::Judged(report) => report.to_json(ReportKind::Judged),
            Event::SearchRequested(prompt) => {
                json!({"event": "search_requested", "prompt": prompt.to_json()})
            }
            Event::Found(found) => found.to_json(),
            Event::Listed(listed) => listed.to_json(),
            Event::Rendered(rendered) => rendered.to_json(),
            Event::OperationListed(entry) => entry.to_json(),
            Event::Unrecorded(found) => found.to_json(),
            Event::Reviewed(reviewed) => reviewed.to_json(),
            Event::Rejected(rejection) => rejection.to_json(),
        }
    }
}
