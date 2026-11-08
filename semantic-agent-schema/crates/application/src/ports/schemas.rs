use semantic_agent_schema_domain::{Failure, SchemaDefinition};

/// スキーマの置き場への問い合わせ。
pub trait Schemas {
    /// `$id` が `schema_id` のスキーマ自身を返す。無ければ `schema_not_found`。
    /// 公開された言葉のスキーマ（patch ・ judgment-response など）も引ける。
    fn definition(&self, schema_id: &str) -> Result<SchemaDefinition, Failure>;

    /// 具体スキーマ `schema_id` が参照する定義を、推移的に返す。
    /// A が B を、B が C を参照するなら、B と C を返す。`schema_id` 自身は含めない。
    fn referenced_definitions(&self, schema_id: &str) -> Result<Vec<SchemaDefinition>, Failure>;
}
