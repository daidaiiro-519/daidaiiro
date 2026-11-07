//! 出ていく側のポート。引数と戻り値は、domain の型か std の型だけにする。

use semantic_agent_schema_domain::{
    Document, Failure, Intent, Judgment, OperationId, PromptPair, SchemaDefinition,
    StoredOperation, Subject, Timestamp, UnconfirmedIntent, Validation, Violation,
};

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

/// 操作の記録。追記だけで、既存の行を書き換えも消しもしない。
/// 書く操作は `&mut self` で、読む操作は `&self` で受ける。時刻は呼び出し側が渡す。
pub trait Records {
    /// 書く操作の意図を書く。文書を書く前に呼ぶ。同じ操作の id が在れば失敗する。
    fn write_intent(&mut self, intent: &Intent, at: Timestamp) -> Result<(), Failure>;

    /// 意図に対する確定を書く。意図が無い操作の id なら `operation_not_found`。
    fn write_confirmation(&mut self, id: &OperationId, at: Timestamp) -> Result<(), Failure>;

    /// 検証と、それが参照する判定を、1つのトランザクションで追記する。
    /// `judgments` は、検証が参照する判定を含む。`model` は判定したモデルの名前。
    /// 判定は追記のたびに行を足す。同じ判定を書き直せば、それが最新になる。
    fn append_validation(
        &mut self,
        validation: &Validation,
        judgments: &[Judgment],
        model: &str,
        at: Timestamp,
    ) -> Result<(), Failure>;

    /// 判定を対象で引く。同じ対象の判定が複数あれば、後に追記したものを返す。
    fn find(&self, subject: &Subject) -> Result<Option<Judgment>, Failure>;

    /// 操作を id で引く。無ければ `operation_not_found`。
    fn operation(&self, id: &OperationId) -> Result<StoredOperation, Failure>;

    /// 確定のない意図の一覧を、書いた順に返す。
    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure>;
}
