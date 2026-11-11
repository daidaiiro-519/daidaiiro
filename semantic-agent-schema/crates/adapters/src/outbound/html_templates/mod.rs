//! 描画のテンプレートの処理（minijinja）。`PageTemplates` の実装。
//!
//! 使う側のテンプレートも、基盤が持つカタログのテンプレートも、同じ設定で描く。HTML の自動のエスケープは、
//! テンプレートのファイル名に依らず必ず掛ける。関数 ・ フィルターは足さず、minijinja の組み込みだけを使う。
//! テンプレートに渡すのは `value`（インスタンス）・ `tokens`（デザイントークン）・ `changes`（変わった位置の一覧）だけである。
//! 描く前の静的な読み取り（欄 ・ `<script>` と `<style>` への差し込み ・ JS の構文）は `analysis` が持つ。

mod analysis;
mod elements;
mod script;
mod syntax;

use minijinja::value::Serde;
use minijinja::{AutoEscape, Environment, UndefinedBehavior, context};
use semantic_agent_schema_application::TemplateSource;
use semantic_agent_schema_application::ports::PageTemplates;
use semantic_agent_schema_domain::{ErrorCode, Failure};
use serde_json::Value;

/// 基盤が持つカタログのテンプレート。
const CATALOG: &str = include_str!("../../../templates/catalog.html.j2");
const CATALOG_NAME: &str = "semantic-agent-schema/catalog.html";

/// 基盤が持つ、変更の確認の枠のテンプレート。
const REVIEW: &str = include_str!("../../../templates/review.html.j2");
/// 基盤が持つ、Concrete（Abstract に従う文書）の表示のテンプレート。
const CONCRETE_VIEW: &str = include_str!("../../../templates/concrete-view.html.j2");
const CONCRETE_VIEW_NAME: &str = "semantic-agent-schema/concrete-view.html";
const REVIEW_NAME: &str = "semantic-agent-schema/review.html";

/// minijinja で描く PageTemplates。
#[derive(Debug, Default, Clone, Copy)]
pub struct HtmlTemplates;

fn failure(name: &str, error: &minijinja::Error) -> Failure {
    let line = error.line().and_then(|line| u32::try_from(line).ok());
    let at = line.map_or_else(|| name.to_owned(), |line| format!("{name} の {line} 行"));
    let failure = Failure::new(
        ErrorCode::TemplateInvalid,
        name,
        format!("{at}：テンプレートを描画できない（{error:#}）"),
        &format!("{at} を、minijinja の記法と、渡す名前（value ・ tokens ・ changes）に直す"),
    );
    match line {
        Some(line) => failure.with_line(line),
        None => failure,
    }
}

fn render_text(
    name: &str,
    text: &str,
    value: &Value,
    tokens: &Value,
    changes: &Value,
) -> Result<String, Failure> {
    let mut environment = Environment::new();
    // ファイル名の拡張子に依らず、HTML としてエスケープする。無い欄は空にし、無い欄の下の読み取りでは止めない
    // （無い名前は、描く前の静的な読み取りが断る）
    environment.set_auto_escape_callback(|_| AutoEscape::Html);
    environment.set_undefined_behavior(UndefinedBehavior::Chainable);
    environment.set_syntax(syntax::config().map_err(|error| failure(name, &error))?);
    environment
        .add_template_owned(name.to_owned(), text.to_owned())
        .map_err(|error| failure(name, &error))?;
    environment
        .get_template(name)
        .and_then(|template| {
            template.render(context! {
                value => Serde(value),
                tokens => Serde(tokens),
                changes => Serde(changes),
            })
        })
        .map_err(|error| failure(name, &error))
}

impl PageTemplates for HtmlTemplates {
    fn analyze(
        &self,
        template: &TemplateSource,
    ) -> Result<semantic_agent_schema_application::TemplateAnalysis, Failure> {
        analysis::analyze(template)
    }

    fn render(
        &self,
        template: &TemplateSource,
        value: &Value,
        tokens: &Value,
        changes: &Value,
    ) -> Result<String, Failure> {
        render_text(
            template.path.as_str(),
            &template.text,
            value,
            tokens,
            changes,
        )
    }

    fn render_concrete_view(&self, view: &Value) -> Result<String, Failure> {
        render_text(
            CONCRETE_VIEW_NAME,
            &CONCRETE_VIEW.replace("\r\n", "\n"),
            view,
            &Value::Null,
            &Value::Null,
        )
    }

    fn render_review(&self, review: &Value) -> Result<String, Failure> {
        render_text(
            REVIEW_NAME,
            &REVIEW.replace("\r\n", "\n"),
            review,
            &Value::Null,
            &Value::Null,
        )
    }

    fn render_catalog(&self, catalog: &Value) -> Result<String, Failure> {
        render_text(
            CATALOG_NAME,
            &CATALOG.replace("\r\n", "\n"),
            catalog,
            &Value::Null,
            &Value::Null,
        )
    }
}
