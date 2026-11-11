//! prompt の text。生成の依頼 ・ 判定の依頼 ・ 直す依頼の材料を、組み込みのテンプレートで Markdown の文字列にする。

use semantic_agent_schema_application::ports::PromptTexts;
use semantic_agent_schema_domain::{
    Failure, GenerationRequest, ImprovementRequest, JudgmentRequest, UpdateRequest,
};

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
    fn generation_request(&self, request: &GenerationRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/generation_request.md.j2", &request.to_json())
    }

    fn judgment_request(&self, request: &JudgmentRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/judgment_request.md.j2", &request.to_json())
    }

    fn update_request(&self, request: &UpdateRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/update_request.md.j2", &request.to_json())
    }

    fn improvement_request(&self, request: &ImprovementRequest) -> Result<String, Failure> {
        self.templates
            .render("prompt/improvement_request.md.j2", &request.to_json())
    }
}
