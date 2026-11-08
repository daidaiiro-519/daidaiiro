//! 失敗（Failure）から拒否（Rejection）を作る。
//!
//! 置き場所が adapters なのは、定型文を持つ内部データ（data/error-messages.json）が adapters にあり、
//! application はそれを使えない（依存の向きは domain ← application ← adapters）ため。
//! 拒否の instruction は、失敗が自分の次にすること（位置や出どころを含む文）を持っていればそれ、
//! 持っていなければ内部データの code ごとの定型文（next_action）にする。
//! next（次に実行するコマンド行）は、どのコマンドをどの引数で実行したかを知る呼び出し側が渡す。

use semantic_agent_schema_application::Rejection;
use semantic_agent_schema_domain::{ErrorCode, Failure};
use serde_json::Value;

/// code ごとの定型文と、使われるユースケースを持つ内部データ。code の値と意味は error-code.schema.json が持つ。
const ERROR_MESSAGES: &str = include_str!("../data/error-messages.json");

/// code ごとの定型文（内部データの next_action）。一覧に無い code や空の文なら `None`。
pub fn template_instruction(code: ErrorCode) -> Option<String> {
    let codes: Value = serde_json::from_str(ERROR_MESSAGES).ok()?;
    let text = codes["codes"][code.as_str()]["next_action"].as_str()?;
    (!text.is_empty()).then(|| text.to_owned())
}

/// 失敗から拒否を作る。
pub fn rejection_for(failure: Failure, next: String) -> Rejection {
    let own = failure.next_action();
    let instruction = if own.is_empty() {
        template_instruction(failure.code()).unwrap_or_else(|| failure.message().to_owned())
    } else {
        own.to_owned()
    };
    Rejection::new(failure, instruction, next)
}
