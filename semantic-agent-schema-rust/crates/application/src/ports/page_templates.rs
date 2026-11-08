use crate::use_cases::{TemplateAnalysis, TemplateSource};
use semantic_agent_schema_domain::Failure;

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
