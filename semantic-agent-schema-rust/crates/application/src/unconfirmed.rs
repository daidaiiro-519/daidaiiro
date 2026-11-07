//! 確定のない意図の報告。書き込みの途中で止まった操作を、読むときに見つける。

use semantic_agent_schema_domain::{ErrorCode, Failure};

use crate::ports::Records;

/// 確定のない意図を、`write_unconfirmed` の Failure の一覧にして返す（書いた順）。
/// 自動では直さない。文書と記録のどちらが進んでいるかは、Failure の path の文書を読んで確かめる。
pub fn unconfirmed_intent_failures<R: Records>(records: &R) -> Result<Vec<Failure>, Failure> {
    Ok(records
        .unconfirmed_intents()?
        .into_iter()
        .map(|intent| {
            Failure::new(
                ErrorCode::WriteUnconfirmed,
                intent.path.as_str(),
                format!(
                    "操作 {} の書き込みが、意図の行だけで確定の行が無い（{}、内容のハッシュ {}）",
                    intent.id,
                    intent.kind.as_str(),
                    intent.content_hash
                ),
                "path の文書を読み、書こうとした内容のハッシュと同じなら書き込みは終わっている。違えば、同じ操作をやり直す",
            )
        })
        .collect())
}
