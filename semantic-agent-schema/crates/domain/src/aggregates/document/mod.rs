//! 集約「ドキュメント」。根は `Document`。書く操作の型の状態（`Write`）と、作法の確認（`convention`）を含む。

pub mod convention;
#[allow(clippy::module_inception)]
pub mod document;
pub mod write;
