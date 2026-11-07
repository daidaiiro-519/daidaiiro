//! 業務の規則。外の技術を知らない。
//! 値オブジェクト（Path ・ ContentHash ・ Pointer ・ Change）、失敗（Failure）、
//! 集約（Document）、検査の結果（Violation ・ PromptPair ・ SchemaDefinition）、
//! 具体スキーマ（Concrete ・ Rule ・ RulePair）、作法の確認（convention ・ Conformance）、書く操作（Write）、
//! 判定の対象（Subject）・ 判定（Judgment）・ 網羅を求める（coverage）・ 判定を受け取る（accept）・ 集約（Validation）、
//! 記録に書く・読む値（Intent ・ StoredOperation ・ Timestamp）を持つ。

mod acceptance;
mod canonical;
mod change;
mod concrete;
pub mod convention;
mod coverage;
mod document;
mod failure;
mod hash;
pub mod ids;
mod judgment;
mod path;
mod pointer;
mod prompt_pair;
mod record;
mod rule;
mod schema_definition;
mod subject;
mod subtrees;
#[cfg(test)]
mod test_support;
mod validation;
mod violation;
mod write;

pub use acceptance::{Answer, accept};
pub use change::{Change, ChangeOp};
pub use concrete::{Concrete, RulePair};
pub use convention::Conformance;
pub use coverage::{Coverage, coverage};
pub use document::Document;
pub use failure::{ErrorCode, Failure};
pub use hash::ContentHash;
pub use judgment::{By, Judgment, JudgmentId, Verdict};
pub use path::Path;
pub use pointer::Pointer;
pub use prompt_pair::PromptPair;
pub use record::{Intent, StoredOperation, Timestamp, UnconfirmedIntent};
pub use rule::Rule;
pub use schema_definition::SchemaDefinition;
pub use subject::{IDENTITY_VERSION, Subject, subjects};
pub use validation::{OperationId, OperationKind, Validation};
pub use violation::Violation;
pub use write::Write;
