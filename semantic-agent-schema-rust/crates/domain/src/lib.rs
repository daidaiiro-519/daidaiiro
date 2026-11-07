//! 業務の規則。外の技術を知らない。
//! 値オブジェクト（Path ・ ContentHash ・ Pointer ・ Change）、失敗（Failure）、
//! 集約（Document）、検査の結果（Violation ・ PromptPair ・ SchemaDefinition）を持つ。

mod change;
mod document;
mod failure;
mod hash;
pub mod ids;
mod path;
mod pointer;
mod prompt_pair;
mod schema_definition;
mod violation;

pub use change::{Change, ChangeOp};
pub use document::Document;
pub use failure::{ErrorCode, Failure};
pub use hash::ContentHash;
pub use path::Path;
pub use pointer::Pointer;
pub use prompt_pair::PromptPair;
pub use schema_definition::SchemaDefinition;
pub use violation::Violation;
