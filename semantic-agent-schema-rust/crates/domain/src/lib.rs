//! 業務の規則。外の技術を知らない。
//! 値オブジェクト（Path ・ ContentHash ・ Pointer ・ Change）、失敗（Failure）、
//! 公開された言葉の $id（ids）、集約（Document）を持つ。

mod change;
mod document;
mod failure;
mod hash;
pub mod ids;
mod path;
mod pointer;

pub use change::{Change, ChangeOp};
pub use document::Document;
pub use failure::{ErrorCode, Failure};
pub use hash::ContentHash;
pub use path::Path;
pub use pointer::Pointer;
