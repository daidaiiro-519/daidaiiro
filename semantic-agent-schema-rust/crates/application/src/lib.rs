//! ユースケースと、出ていく側の port。
//!
//! ユースケースは関数で、port を generics の引数（trait bound）で受ける。
//! 中核のユースケース（作成 ・ 更新 ・ 検証 ・ 意味的な検証）と、補完のユースケース（検索 ・ 記録の参照）は、
//! イベント（[`Event`]）の並びか、失敗（Failure）を返す。
//! 失敗をイベント rejected に直すのは、出力の層の仕事である。

mod assess;
mod commands;
mod commit;
mod create;
mod event;
mod judge;
mod outcome;
pub mod ports;
mod prompt;
mod subschema;
mod supporting;
mod unconfirmed;
mod update;
mod validate;

pub use commands::Invocation;
pub use create::{CreateInput, create};
pub use event::{Counts, Event, Rejection, Written};
pub use judge::{JudgeInput, JudgmentResponse, judge};
pub use outcome::{Guidance, JudgmentLine, Outcome};
pub use prompt::{
    Prompt, PromptViolation, Step, generation_requested, judgment_prompt, update_requested,
};
pub use subschema::Subschema;
pub use supporting::{
    Condition, Detail, Found, Listed, Log, LogQuery, Match, SearchMatch, SearchPrompt,
    SearchResponse, log, search_matches, search_requested, search_where,
};
pub use unconfirmed::unconfirmed_writes;
pub use update::{UpdateInput, update};
pub use validate::{ValidateInput, validate};

#[cfg(test)]
mod testing;

#[cfg(test)]
mod write_tests;

#[cfg(test)]
mod read_tests;
