use semantic_agent_schema_domain::{Document, Failure, PromptPair, Violation};

/// スキーマの検査。スキーマは `$id` で指す。
pub trait Validator {
    /// 文書を `schema_id` のスキーマに照らし、違反の一覧を返す。空なら通った。
    fn check(&self, schema_id: &str, document: &Document) -> Result<Vec<Violation>, Failure>;

    /// 文書を `schema_id` のスキーマに照らし、x-prompt の組（通ったものだけ）を返す。
    /// 違反があっても組は返る。違反は `check` で求める。
    fn evaluate(&self, schema_id: &str, document: &Document) -> Result<Vec<PromptPair>, Failure>;
}
