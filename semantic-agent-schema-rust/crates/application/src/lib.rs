//! ユースケースと、出ていく側の port。
//!
//! ユースケースは関数で、port を generics の引数（trait bound）で受ける。
//! 書く操作（作成 ・ 更新）は、イベント（[`Event`]）の並びか、失敗（Failure）を返す。
//! 失敗をイベント rejected に直すのは、出力の層の仕事である。

mod assess;
mod commands;
mod commit;
mod create;
mod event;
pub mod ports;
mod prompt;
mod subschema;
mod unconfirmed;
mod update;

pub use commands::Invocation;
pub use create::{CreateInput, create};
pub use event::{Counts, Event, Rejection, Written};
pub use prompt::{
    Prompt, PromptViolation, Step, generation_requested, judgment_prompt, update_requested,
};
pub use subschema::Subschema;
pub use unconfirmed::unconfirmed_writes;
pub use update::{UpdateInput, update};

#[cfg(test)]
mod testing;

#[cfg(test)]
mod write_tests;
