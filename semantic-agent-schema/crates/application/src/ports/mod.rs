//! 出ていく側のポート。引数と戻り値は、domain の型か std の型だけにする（依頼の材料も domain の値）。

mod clock;
mod commits;
mod documents;
mod page_templates;
mod patcher;
mod prompt_texts;
mod records;
mod schemas;
mod validator;
mod write_lock;

pub use clock::Clock;
pub use commits::Commits;
pub use documents::Documents;
pub use page_templates::PageTemplates;
pub use patcher::{Patched, Patcher};
pub use prompt_texts::PromptTexts;
pub use records::Records;
pub use schemas::Schemas;
pub use validator::Validator;
pub use write_lock::WriteLock;

#[cfg(test)]
pub(crate) mod testing;
