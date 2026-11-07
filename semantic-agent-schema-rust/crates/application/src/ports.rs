//! 出ていく側のポート。引数と戻り値は、domain の型か std の型だけにする。

use semantic_agent_schema_domain::{Document, Failure, PromptPair, SchemaDefinition, Violation};

/// スキーマの検査。スキーマは `$id` で指す。
pub trait Validator {
    /// 文書を `schema_id` のスキーマに照らし、違反の一覧を返す。空なら通った。
    fn check(&self, schema_id: &str, document: &Document) -> Result<Vec<Violation>, Failure>;

    /// 文書を `schema_id` のスキーマに照らし、x-prompt の組（通ったものだけ）を返す。
    /// 違反があっても組は返る。違反は `check` で求める。
    fn evaluate(&self, schema_id: &str, document: &Document) -> Result<Vec<PromptPair>, Failure>;
}

/// スキーマの置き場への問い合わせ。
pub trait Schemas {
    /// 具体スキーマ `schema_id` が参照する定義を、推移的に返す。
    /// A が B を、B が C を参照するなら、B と C を返す。`schema_id` 自身は含めない。
    fn referenced_definitions(&self, schema_id: &str) -> Result<Vec<SchemaDefinition>, Failure>;
}
