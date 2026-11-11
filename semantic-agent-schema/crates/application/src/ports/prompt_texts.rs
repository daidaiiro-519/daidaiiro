use semantic_agent_schema_domain::{
    Failure, GenerationRequest, ImprovementRequest, JudgmentRequest, UpdateRequest,
};

/// prompt の text（AI が読む Markdown の文字列）を作る。材料は依頼ごとの受動的なデータで、整形は実装が持つ。
/// 作れなければ `template_invalid`。
pub trait PromptTexts {
    /// 生成の依頼の text。
    fn generation_request(&self, request: &GenerationRequest) -> Result<String, Failure>;

    /// 判定の依頼の text。
    fn judgment_request(&self, request: &JudgmentRequest) -> Result<String, Failure>;

    /// 直す依頼の text。
    fn update_request(&self, request: &UpdateRequest) -> Result<String, Failure>;

    /// 改善の依頼の text。
    fn improvement_request(&self, request: &ImprovementRequest) -> Result<String, Failure>;
}
