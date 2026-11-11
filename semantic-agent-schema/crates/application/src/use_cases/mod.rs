//! ユースケース。中核（生成の依頼 ・ 作成 ・ 更新 ・ 検証 ・ 判定 ・ 改善）と、補完（描画 ・ 記録の参照と変更の確認）。
//! 補完は、中核の判定 ・ 検証の部品を使わない。

pub(crate) mod assess;
pub(crate) mod commit;
pub(crate) mod create;
pub(crate) mod describe;
pub(crate) mod history;
pub(crate) mod improve;
pub(crate) mod judge;
pub(crate) mod rendering;
pub(crate) mod subschema;
pub(crate) mod unconfirmed;
pub(crate) mod update;
pub(crate) mod validate;
pub(crate) mod validation_report;

#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod write_tests;

pub use assess::machine_violations;
pub use create::{CreateInput, create};
pub use describe::describe;
pub use history::{
    ChangeEntry, FollowerCounts, HistoryQuery, HistoryResult, JudgmentEntry, OperationEntry,
    ReviewCounts, Reviewed, Unrecorded, history, review,
};
pub use improve::{ImproveInput, improve};
pub use judge::{JudgeInput, JudgmentResponse, judge};
pub use rendering::{
    Injection, Reference, RenderInput, Rendered, Root, Step, TemplateAnalysis, TemplateSource,
    render,
};
pub use subschema::PromptSubschema;
pub use unconfirmed::unconfirmed_intent_failures;
pub use update::{UpdateInput, update};
pub use validate::{ValidateInput, validate};
pub use validation_report::{
    NextAction, ReportEvent, ReportKind, ReportedJudgment, ValidationReport,
};
