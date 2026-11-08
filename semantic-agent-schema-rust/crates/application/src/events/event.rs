//! イベント。コマンドが返す JSON の 1 行で、ユースケースで起きたことの過去形。
//! 形は published-language/event.schema.json が決める。ここには、全ユースケースのイベントを置く。

use semantic_agent_schema_domain::{ContentHash, Failure, Path};
use serde_json::{Value, json};

use crate::events::prompt::Prompt;
use crate::use_cases::rendering::Rendered;
use crate::use_cases::search::{ListedOperation, SearchPrompt, SearchResult};
use crate::use_cases::validation_report::ValidationReport;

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
    /// （続く judgment_requested の prompt が次にすることを持つ）。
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
    GenerationRequested(Prompt),
    /// 更新の prompt を返した。
    UpdateRequested(Prompt),
    /// 文書を作った。
    Created(WriteResult),
    /// 文書を更新した。
    Updated(WriteResult),
    /// 判定を求める組があるので、判定の prompt を返した。
    JudgmentRequested {
        prompt: Prompt,
        counts: VerdictCounts,
    },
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
    /// 拒否した。
    Rejected(Rejection),
}

impl Event {
    /// event.schema.json に通る JSON の値にする。
    pub fn to_json(&self) -> Value {
        match self {
            Event::GenerationRequested(prompt) => {
                json!({"event": "generation_requested", "prompt": prompt.to_json()})
            }
            Event::UpdateRequested(prompt) => {
                json!({"event": "update_requested", "prompt": prompt.to_json()})
            }
            Event::Created(written) => written.to_json("created"),
            Event::Updated(written) => written.to_json("updated"),
            Event::JudgmentRequested { prompt, counts } => json!({
                "event": "judgment_requested",
                "prompt": prompt.to_json(),
                "counts": counts.to_json(),
            }),
            Event::Validated(report) => report.to_json("validated"),
            Event::Judged(report) => report.to_json("judged"),
            Event::SearchRequested(prompt) => {
                json!({"event": "search_requested", "prompt": prompt.to_json()})
            }
            Event::Found(found) => found.to_json(),
            Event::Listed(listed) => listed.to_json(),
            Event::Rendered(rendered) => rendered.to_json(),
            Event::Rejected(rejection) => rejection.to_json(),
        }
    }
}
