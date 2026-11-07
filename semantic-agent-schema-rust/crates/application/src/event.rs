//! イベント。コマンドが返す JSON の 1 行で、ユースケースで起きたことの過去形。
//! 形は published-language/event.schema.json が決める。ここには、全ユースケースのイベントを置く。

use semantic_agent_schema_domain::{ContentHash, Failure, Path};
use serde_json::{Value, json};

use crate::outcome::Outcome;
use crate::prompt::Prompt;
use crate::supporting::{Found, Listed, SearchPrompt};

/// 判定の数。verdict ごとに数え、判定が無い組は `not_judged` に数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub verified: u64,
    pub violated: u64,
    pub unverified: u64,
    pub not_judged: u64,
}

impl Counts {
    pub(crate) fn to_json(self) -> Value {
        json!({
            "verified": self.verified,
            "violated": self.violated,
            "unverified": self.unverified,
            "not-judged": self.not_judged,
        })
    }
}

/// 文書を書いた結果（created と updated が持つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// 操作の通し番号。操作の id は `<種類>:<通し番号>`。
    pub id: u64,
    pub path: Path,
    /// 文書の `$schema`。
    pub schema_id: String,
    /// 書いたあとの内容のハッシュ。
    pub content_hash: ContentHash,
    /// 次にすることのコマンド行。
    pub next: String,
}

impl Written {
    fn to_json(&self, event: &str) -> Value {
        json!({
            "event": event,
            "id": self.id,
            "path": self.path.as_str(),
            "schemaId": self.schema_id,
            "contentHash": self.content_hash.as_str(),
            "next": self.next,
        })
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
    Created(Written),
    /// 文書を更新した。
    Updated(Written),
    /// 判定を求める組があるので、判定の prompt を返した。
    JudgmentRequested { prompt: Prompt, counts: Counts },
    /// 検証した。機械的な検証の結果と、網羅の状況。
    Validated(Outcome),
    /// 判定の response を受け取って記録した。
    Judged(Outcome),
    /// 問いで探す prompt を返した。
    SearchRequested(SearchPrompt),
    /// 範囲の中を探して、見つけた位置を返した。
    Found(Found),
    /// 操作の記録の 1 件を返した。
    Listed(Listed),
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
            Event::Validated(outcome) => outcome.to_json("validated"),
            Event::Judged(outcome) => outcome.to_json("judged"),
            Event::SearchRequested(prompt) => {
                json!({"event": "search_requested", "prompt": prompt.to_json()})
            }
            Event::Found(found) => found.to_json(),
            Event::Listed(listed) => listed.to_json(),
            Event::Rejected(rejection) => rejection.to_json(),
        }
    }
}
