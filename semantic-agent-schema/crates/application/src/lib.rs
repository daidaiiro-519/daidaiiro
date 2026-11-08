//! ユースケースと、出ていく側の port。
//!
//! ユースケースは関数で、port を generics の引数（trait bound）で受ける。
//! 中核のユースケース（作成 ・ 更新 ・ 検証 ・ 意味的な検証）と、補完のユースケース（検索 ・ 記録の参照 ・ 描画）は、
//! イベント（[`Event`]）の並びか、失敗（Failure）を返す。
//! 失敗をイベント rejected に直すのは、出力の層の仕事である。

mod events;
pub mod ports;
mod use_cases;

pub use events::{
    Arg, Call, Event, ExampleText, GenerationPrompt, JudgmentRequest, NextCommands, Rejection,
    RelatedValue, RuleSection, Surface, UpdateRequest, UpdateStep, VerdictCounts, ViolationText,
    WriteResult, generation_requested, judgment_text, schema_id_in_json, update_requested,
};
pub use use_cases::{
    CreateInput, Injection, JudgmentResponse, ListedOperation, LogQuery, LogResult,
    MatchedLocation, NextAction, OperationDetail, PromptSubschema, Reference, RenderInput,
    Rendered, ReportEvent, ReportKind, ReportedJudgment, ResponseMatch, Root, SearchCondition,
    SearchPrompt, SearchResponse, SearchResult, SemanticValidateInput, Step, TemplateAnalysis,
    TemplateSource, UpdateInput, ValidateInput, ValidationReport, create, log, machine_violations,
    receive_matches, render, search_by_conditions, search_requested, semantic_validate,
    unconfirmed_intent_failures, update, validate,
};
