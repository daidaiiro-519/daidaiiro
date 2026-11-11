//! ユースケース describe（生成の依頼）。作る文書の Concrete から、位置ごとの x-prompt を 1 回ずつ並べ、
//! 先頭に文書の目的を置いた生成の依頼を返す。記録しない。

use semantic_agent_schema_domain::{Failure, Path};

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::prompt::generation_material;
use crate::ports::{PromptTexts, Schemas};

/// 生成の依頼を返す。
///
/// 事前：作る文書の Concrete（`schema_id`）が決まっている。
/// 成功：位置ごとの x-prompt と、文書の目的（ルートの x-prompt の meaning）を持つ生成の依頼が、`described` で返る。
/// 作成の呼び出し（next）も依頼が持つ。
/// 失敗：文書も記録も変わらない。Concrete が無ければ `schema_not_found`。
pub fn describe<S: Schemas, T: PromptTexts>(
    schemas: &S,
    texts: &T,
    path: &Path,
    schema_id: &str,
    next_commands: &NextCommands,
) -> Result<Event, Failure> {
    let material = generation_material(schemas, path, schema_id, next_commands)?;
    Ok(Event::Described(texts.generation_request(&material)?))
}
