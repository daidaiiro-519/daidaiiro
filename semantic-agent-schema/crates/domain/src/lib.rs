//! 業務の規則。外の技術を知らない。
//! 値オブジェクト（Path ・ ContentHash ・ Pointer ・ Change）、失敗（Failure）、
//! 集約（Document）、検査の結果（Violation ・ PromptPair ・ SchemaDefinition）、
//! 具体スキーマ（Concrete ・ Rule ・ RulePair）、作法の確認（convention ・ Conformance）、書く操作（Write）、
//! 判定の対象（JudgmentTarget）・ 判定（Judgment）・ 理由（Reason）・ 依頼の材料（JudgmentRequest ・ UpdateRequest ・ GenerationRequest）・ 網羅を求める（require_coverage）・ 判定を受け取る（receive_judgments）・ 変更点を求める（Changes）・ 依頼の材料を作る（judgment_material ・ update_material）・ 改善の材料を集める（gather_improvement_material）・ 直した違反を結ぶ（link_fixed_violations）・ 集約（Operation）、
//! 記録に書く・読む値（WriteIntent ・ OperationRecord ・ Timestamp）を持つ。

mod aggregates;
mod failure;
mod services;
mod support;
mod values;

pub use aggregates::document::convention;
pub use support::ids;

pub use aggregates::document::convention::Conformance;
pub use aggregates::document::document::Document;
pub use aggregates::document::write::Write;
pub use aggregates::operation::operation::{Operation, OperationId, OperationKind};
pub use aggregates::operation::violation::Violation;
pub use failure::{ErrorCode, Failure};
pub use services::changes::{ChangedPosition, Changes, changed_positions};
pub use services::coverage::{Coverage, require_coverage};
pub use services::improvement_material::{
    DocumentNow, ImprovementMaterial, PositionFindings, SkipReason, SkippedDocument,
    SubschemaRules, gather_improvement_material, value_now,
};
pub use services::link_fixed::link_fixed_violations;
pub use services::receive_judgment::{ReceivedJudgment, receive_judgments};
pub use services::request_material::{
    JudgmentHead, MaterialContext, RuleSource, RuleUse, UpdateHead, ViolationInput,
    judgment_material, target_text, update_material,
};
pub use values::change::{Change, ChangeOp};
pub use values::concrete::{Concrete, RulePair};
pub use values::hash::ContentHash;
pub use values::judgment::{JudgedBy, Judgment, JudgmentId, Verdict};
pub use values::judgment_target::{IDENTITY_VERSION, JudgmentTarget, judgment_targets};
pub use values::path::Path;
pub use values::pointer::Pointer;
pub use values::prompt_pair::PromptPair;
pub use values::reason::Reason;
pub use values::record::{
    JudgedBaseline, OperationRecord, Timestamp, UnconfirmedIntent, WriteIntent,
};
pub use values::related_field::RelatedField;
pub use values::request_material::{
    ExampleText, GenerationRequest, GenerationStep, ImprovementFinding, ImprovementPosition,
    ImprovementRequest, JudgmentRequest, RelatedValue, RuleSection, SkippedText, TargetText,
    UpdateRequest, UpdateStep, ViolationText,
};
pub use values::rule::Rule;
pub use values::schema_definition::SchemaDefinition;
