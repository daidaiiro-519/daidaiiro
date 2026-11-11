//! コマンドが返す値。イベント ・ prompt ・ 次にすること。依頼の材料は domain が持つ。

pub(crate) mod event;
pub(crate) mod next_commands;
pub(crate) mod prompt;

pub use event::{Event, Rejection, VerdictCounts, WriteResult};
pub use next_commands::{Arg, Call, NextCommands, Surface};
pub use prompt::{GenerationPrompt, generation_requested, schema_id_in_json, update_requested};
