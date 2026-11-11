use crate::use_cases::{TemplateAnalysis, TemplateSource};
use semantic_agent_schema_domain::Failure;

/// 描画のテンプレートの処理（HTML）。テンプレートの記法と処理系は実装が持つ。
/// 描くときにテンプレートへ渡すのは、`value`（インスタンス）・ `tokens`（デザイントークン）・ `changes`（変わった位置の一覧）だけである。
pub trait PageTemplates {
    /// 描く前に、テンプレートを静的に読む。記法の誤り（`<script>` の JS の構文の誤りを含む）は `template_invalid`。
    /// 読む欄 ・ 渡していない名前 ・ `<script>` と `<style>` への値の差し込みは、結果で返す。
    fn analyze(&self, template: &TemplateSource) -> Result<TemplateAnalysis, Failure>;

    /// テンプレートに `value` ・ `tokens` ・ `changes` を渡して描く。描けなければ `template_invalid`。
    /// `changes` は、変わった位置の並び（各要素は `location` と `op`）。描画だけのときは空の配列。
    fn render(
        &self,
        template: &TemplateSource,
        value: &serde_json::Value,
        tokens: &serde_json::Value,
        changes: &serde_json::Value,
    ) -> Result<String, Failure>;

    /// 基盤が持つ表示で、Concrete（Abstract に従う文書）を描く。整形した JSON を行ごとに並べ、
    /// 変わった位置の行をハイライトする。値は `lines`（各行は `pointer` ・ `text` ・ `op`）と `style`。
    fn render_concrete_view(&self, view: &serde_json::Value) -> Result<String, Failure>;

    /// 基盤が持つ変更の確認の枠のテンプレートに、確認の値を渡して描く。
    /// 確認の値は、描いた文書の HTML ・ 変わった位置ごとのカード ・ 枠の色と文字の大きさを持つ。
    fn render_review(&self, review: &serde_json::Value) -> Result<String, Failure>;

    /// 基盤が持つカタログのテンプレートに、カタログの値を渡して描く。
    fn render_catalog(&self, catalog: &serde_json::Value) -> Result<String, Failure>;
}
