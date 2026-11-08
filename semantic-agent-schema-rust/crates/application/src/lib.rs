//! ユースケースと、出ていく側の port。
//!
//! ユースケースは関数で、port を generics の引数（trait bound）で受ける。
//! 中核のユースケース（作成 ・ 更新 ・ 検証 ・ 意味的な検証）と、補完のユースケース（検索 ・ 記録の参照 ・ 描画）は、
//! イベント（[`Event`]）の並びか、失敗（Failure）を返す。
//! 失敗をイベント rejected に直すのは、出力の層の仕事である。

mod assess;
mod commit;
mod create;
mod event;
mod next_commands;
pub mod ports;
mod prompt;
mod rendering;
mod request;
mod search;
mod semantic_validate;
mod subschema;
mod unconfirmed;
mod update;
mod validate;
mod validation_report;

pub use assess::machine_violations;
pub use create::{CreateInput, create};
pub use event::{Event, Rejection, VerdictCounts, WriteResult};
pub use next_commands::NextCommands;
pub use prompt::{Prompt, PromptBody, generation_requested, judgment_prompt, update_requested};
pub use rendering::{
    Injection, Reference, RenderInput, Rendered, Root, Step, TemplateAnalysis, TemplateSource,
    render,
};
pub use request::{
    ExampleText, JudgmentRequest, RelatedValue, RuleSection, UpdateRequest, UpdateStep,
    ViolationText,
};
pub use search::{
    ListedOperation, LogQuery, LogResult, MatchedLocation, OperationDetail, ResponseMatch,
    SearchCondition, SearchPrompt, SearchResponse, SearchResult, log, receive_matches,
    search_by_conditions, search_requested,
};
pub use semantic_validate::{JudgmentResponse, SemanticValidateInput, semantic_validate};
pub use subschema::PromptSubschema;
pub use unconfirmed::unconfirmed_intent_failures;
pub use update::{UpdateInput, update};
pub use validate::{ValidateInput, validate};
pub use validation_report::{NextAction, ReportedJudgment, ValidationReport};

#[cfg(test)]
mod testing;

#[cfg(test)]
mod write_tests;

#[cfg(test)]
mod read_tests;
