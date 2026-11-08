//! prompt の text。判定の依頼と直す依頼の材料を、組み込みのテンプレートで Markdown の文字列にする。

use semantic_agent_schema_application::ports::PromptTexts;
use semantic_agent_schema_application::{JudgmentRequest, UpdateRequest};
use semantic_agent_schema_domain::Failure;

use crate::outbound::templates::Templates;

/// Markdown の text を作る PromptTexts。
pub struct MarkdownTexts {
    templates: Templates,
}

impl MarkdownTexts {
    pub fn new() -> Result<Self, Failure> {
        Ok(Self {
            templates: Templates::built_in()?,
        })
    }
}

impl PromptTexts for MarkdownTexts {
    fn judgment_request(&self, request: &JudgmentRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/judgment_request.md.j2", request)
    }

    fn update_request(&self, request: &UpdateRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/update_request.md.j2", request)
    }
}
