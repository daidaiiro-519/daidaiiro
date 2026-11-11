//! ユースケースと、出ていく側の port。
//!
//! ユースケースは関数で、port を generics の引数（trait bound）で受ける。
//! 中核のユースケース（生成の依頼 ・ 作成 ・ 更新 ・ 検証 ・ 判定 ・ 改善）と、補完のユースケース（描画 ・ 記録の参照 ・ 変更の確認）は、
//! イベント（[`Event`]）の並びか、失敗（Failure）を返す。
//! 失敗をイベント rejected に直すのは、出力の層の仕事である。

mod events;
pub mod ports;
mod use_cases;

pub use events::{
    Arg, Call, Event, NextCommands, Rejection, Surface, VerdictCounts, WriteResult,
    schema_id_in_json, update_requested,
};
pub use use_cases::{
    ChangeEntry, CreateInput, FollowerCounts, HistoryQuery, HistoryResult, ImproveInput, Injection,
    JudgeInput, JudgmentEntry, JudgmentResponse, NextAction, OperationEntry, PromptSubschema,
    Reference, RenderInput, Rendered, ReportEvent, ReportKind, ReportedJudgment, ReviewCounts,
    Reviewed, Root, Step, TemplateAnalysis, TemplateSource, Unrecorded, UpdateInput, ValidateInput,
    ValidationReport, create, describe, history, improve, judge, machine_violations, render,
    review, unconfirmed_intent_failures, update, validate,
};
