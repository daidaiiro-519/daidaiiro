//! 出ていく側のポート。引数と戻り値は、domain の型か std の型か、依頼の材料（[`JudgmentRequest`] ・ [`UpdateRequest`]。受動的なデータ）だけにする。

use crate::request::{JudgmentRequest, UpdateRequest};
use crate::supporting::{TemplateAnalysis, TemplateSource};
use semantic_agent_schema_domain::{
    Change, Document, Failure, Judgment, JudgmentTarget, OperationId, OperationRecord, Path,
    PromptPair, SchemaDefinition, Timestamp, UnconfirmedIntent, Validation, Violation, WriteIntent,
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
    /// `$id` が `schema_id` のスキーマ自身を返す。無ければ `schema_not_found`。
    /// 公開された言葉のスキーマ（patch ・ judgment-response など）も引ける。
    fn definition(&self, schema_id: &str) -> Result<SchemaDefinition, Failure>;

    /// 具体スキーマ `schema_id` が参照する定義を、推移的に返す。
    /// A が B を、B が C を参照するなら、B と C を返す。`schema_id` 自身は含めない。
    fn referenced_definitions(&self, schema_id: &str) -> Result<Vec<SchemaDefinition>, Failure>;
}

/// 操作の記録。追記だけで、既存の行を書き換えも消しもしない。
/// 書く操作は `&mut self` で、読む操作は `&self` で受ける。時刻は呼び出し側が渡す。
pub trait Records {
    /// 操作の通し番号を 1 つ払い出す。1 から始まり、払い出すたびに増える。
    /// 同じ記録を別の接続やコマンドが使っていても、同じ番号を 2 度払い出さない。
    /// 払い出した番号を使わなくても、その番号は戻らない。
    fn next_sequence(&mut self) -> Result<u64, Failure>;

    /// 書く操作の意図を書く。文書を書く前に呼ぶ。同じ操作の id が在れば失敗する。
    fn write_intent(&mut self, intent: &WriteIntent, at: Timestamp) -> Result<(), Failure>;

    /// 意図に対する確定を書く。意図が無い操作の id なら `operation_not_found`。
    fn write_confirmation(&mut self, id: &OperationId, at: Timestamp) -> Result<(), Failure>;

    /// 検証と、今回新しく受け取った判定を、1つのトランザクションで追記する。
    /// `judgments` は今回新しく受け取った判定だけで、それだけを判定の行として足す。`model` はそれを判定したモデルの名前。
    /// 検証が参照する判定のうち `judgments` に無いものは、記録に既に在る判定でなければならない。
    /// 無ければ `response_mismatch` で、何も書かない。参照の表には、新しい判定と既存の判定の両方を書く。
    fn append_validation(
        &mut self,
        validation: &Validation,
        judgments: &[Judgment],
        model: &str,
        at: Timestamp,
    ) -> Result<(), Failure>;

    /// 判定を対象で引く。同じ対象の判定が複数あれば、後に追記したものを返す。
    fn find_judgment(&self, target: &JudgmentTarget) -> Result<Option<Judgment>, Failure>;

    /// 操作を id で引く。無ければ `operation_not_found`。
    fn find_operation(&self, id: &OperationId) -> Result<OperationRecord, Failure>;

    /// 操作を新しい順に返す。`paths` が空ならすべての path、空でなければその path の操作だけ。
    /// `limit` が `None` なら件数を絞らない。
    fn list_operations(
        &self,
        paths: &[Path],
        limit: Option<usize>,
    ) -> Result<Vec<OperationRecord>, Failure>;

    /// 確定のない意図の一覧を、書いた順に返す。
    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure>;
}

/// 文書の読み書き。パスは working tree からの相対で、置き場所の解決は実装が持つ。
/// 書く操作は `&mut self` で、読む操作は `&self` で受ける。
///
/// 書き込みは、一時ファイルへの書き込み → fsync → 名前の変更の 3 つに分ける。
/// 名前の変更の前に落ちても、`path` の文書は書きかけにならない。
pub trait Documents {
    /// `path` の内容を返す。文書が無ければ `None`。
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure>;

    /// `path` の一時ファイルに内容を書く。`path` の文書は変えない。
    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure>;

    /// `path` の一時ファイルを fsync する。
    fn sync_temporary(&mut self, path: &Path) -> Result<(), Failure>;

    /// `path` の一時ファイルの名前を `path` に変える。これが成功すると、文書が新しい内容になる。
    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure>;

    /// `path` の一時ファイルを消す。無ければ何もしない。書き込みに失敗したあとの片付けに使う。
    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure>;
}

/// JSON Patch を当てた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patched {
    /// 差分を当てたあとの文書の内容。
    pub content: Vec<u8>,
    /// 位置ごとの変更の 1 件。
    pub changes: Vec<Change>,
}

/// 差分の適用（JSON Patch。RFC 6902）。
pub trait Patcher {
    /// 文書の内容 `content` に、差分 `patch`（JSON Patch の文書の文字列）を順に当てる。
    /// `patch` が JSON として読めなければ `invalid_json`、当てられなければ `patch_not_applicable`。
    /// 失敗したときは、部分的に当てた結果を返さない。
    fn apply(&self, content: &[u8], patch: &str) -> Result<Patched, Failure>;
}

/// 現在時刻。domain と application は現在時刻を読まないので、ここから受け取る。
pub trait Clock {
    fn now(&self) -> Timestamp;
}

/// prompt の text（AI が読む Markdown の文字列）を作る。材料は依頼ごとの受動的なデータで、整形は実装が持つ。
/// 作れなければ `template_invalid`。
pub trait PromptTexts {
    /// 判定の依頼の text。
    fn judgment_request(&self, request: &JudgmentRequest) -> Result<String, Failure>;

    /// 直す依頼の text。
    fn update_request(&self, request: &UpdateRequest) -> Result<String, Failure>;
}

/// 描画のテンプレートの処理（HTML）。テンプレートの記法と処理系は実装が持つ。
/// 描くときにテンプレートへ渡すのは、`value`（インスタンス）と `tokens`（デザイントークン）だけである。
pub trait PageTemplates {
    /// 描く前に、テンプレートを静的に読む。記法の誤り（`<script>` の JS の構文の誤りを含む）は `template_invalid`。
    /// 読む欄 ・ 渡していない名前 ・ `<script>` と `<style>` への値の差し込みは、結果で返す。
    fn analyze(&self, template: &TemplateSource) -> Result<TemplateAnalysis, Failure>;

    /// テンプレートに `value` と `tokens` を渡して描く。描けなければ `template_invalid`。
    fn render(
        &self,
        template: &TemplateSource,
        value: &serde_json::Value,
        tokens: &serde_json::Value,
    ) -> Result<String, Failure>;

    /// 基盤が持つカタログのテンプレートに、カタログの値を渡して描く。
    fn render_catalog(&self, catalog: &serde_json::Value) -> Result<String, Failure>;
}
