//! 失敗（Failure）から拒否（Rejection）を作る。
//!
//! 置き場所が adapters なのは、定型文を持つ error-codes.json の埋め込みが adapters の公開面にあり、
//! application はそれを使えない（依存の向きは domain ← application ← adapters）ため。
//! 拒否の instruction は、失敗が自分の次にすること（位置や出どころを含む文）を持っていればそれ、
//! 持っていなければ error-codes.json の code ごとの定型文（next_action）にする。
//! next（次に実行するコマンド行）は、どのコマンドをどの引数で実行したかを知る呼び出し側が渡す。

use semantic_agent_schema_application::Rejection;
use semantic_agent_schema_domain::{ErrorCode, Failure};
use serde_json::Value;

use crate::published_language::error_codes_json;

/// code ごとの定型文（error-codes.json の next_action）。一覧に無い code や空の文なら `None`。
pub fn template_instruction(code: ErrorCode) -> Option<String> {
    let codes: Value = serde_json::from_str(error_codes_json()).ok()?;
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
