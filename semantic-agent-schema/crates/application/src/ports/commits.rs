use semantic_agent_schema_domain::{Failure, Path};

/// Git の最後のコミット（HEAD）。変更の確認（review）が、コミットのときの内容を読むために使う。
pub trait Commits {
    /// `path`（working tree の根からの相対）の、HEAD の内容を返す。
    /// まだコミットが無いとき、`path` が HEAD に無いときは `None`。
    fn head_content(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure>;
}
