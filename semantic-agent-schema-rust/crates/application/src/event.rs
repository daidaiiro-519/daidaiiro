//! イベント。コマンドが返す JSON の 1 行で、ユースケースで起きたことの過去形。
//! 形は published-language/event.schema.json が決める。ここには、書く操作（作成 ・ 更新）が使うものを置く。

use semantic_agent_schema_domain::{ContentHash, Failure, Path};
use serde_json::{Value, json};

use crate::prompt::Prompt;

/// 判定の数。verdict ごとに数え、判定が無い組は `not_judged` に数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub verified: u64,
    pub violated: u64,
    pub unverified: u64,
    pub not_judged: u64,
}

impl Counts {
    fn to_json(self) -> Value {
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

/// 拒否。失敗（Failure）と、次にするコマンド行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub failure: Failure,
    pub next: String,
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
            Event::Rejected(rejection) => json!({
                "event": "rejected",
                "code": rejection.failure.code().as_str(),
                "message": rejection.failure.message(),
                "instruction": rejection.failure.next_action(),
                "next": rejection.next,
            }),
        }
    }
}
