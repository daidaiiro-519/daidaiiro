//! 業務の規則。外の技術を知らない。
//! 値オブジェクト（Path ・ ContentHash ・ Pointer ・ Change）、失敗（Failure）、
//! 集約（Document）、検査の結果（Violation ・ PromptPair ・ SchemaDefinition）、
//! 具体スキーマ（Concrete ・ Rule ・ RulePair）、作法の確認（convention ・ Conformance）、書く操作（Write）を持つ。

mod change;
mod concrete;
pub mod convention;
mod document;
mod failure;
mod hash;
pub mod ids;
mod path;
mod pointer;
mod prompt_pair;
mod rule;
mod schema_definition;
#[cfg(test)]
mod test_support;
mod violation;
mod write;

pub use change::{Change, ChangeOp};
pub use concrete::{Concrete, RulePair};
pub use convention::Conformance;
pub use document::Document;
pub use failure::{ErrorCode, Failure};
pub use hash::ContentHash;
pub use path::Path;
pub use pointer::Pointer;
pub use prompt_pair::PromptPair;
pub use rule::Rule;
pub use schema_definition::SchemaDefinition;
pub use violation::Violation;
pub use write::Write;
