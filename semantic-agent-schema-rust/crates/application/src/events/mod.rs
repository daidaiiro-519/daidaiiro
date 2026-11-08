//! コマンドが返す値。イベント ・ prompt ・ 依頼の材料 ・ 次にすること。

pub(crate) mod event;
pub(crate) mod next_commands;
pub(crate) mod prompt;
pub(crate) mod request;

pub use event::{Event, Rejection, VerdictCounts, WriteResult};
pub use next_commands::NextCommands;
pub use prompt::{
    Prompt, PromptBody, generation_requested, judgment_prompt, schema_id_in_json, update_requested,
};
pub use request::{
    ExampleText, JudgmentRequest, RelatedValue, RuleSection, UpdateRequest, UpdateStep,
    ViolationText,
};
