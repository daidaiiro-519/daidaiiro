use semantic_agent_schema_domain::{Change, Failure};

/// JSON Patch を当てた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patched {
    /// 差分を当てたあとの文書の内容。
    pub content: Vec<u8>,
    /// 位置ごとの変更の 1 件。
    pub changes: Vec<Change>,
}

/// 差分の適用（JSON Patch。RFC 6902）。
pub trait Patcher {
    /// 文書の内容 `content` に、差分 `patch`（JSON Patch の文書の文字列）を順に当てる。
    /// `patch` が JSON として読めなければ `invalid_json`、当てられなければ `patch_not_applicable`。
    /// 失敗したときは、部分的に当てた結果を返さない。
    fn apply(&self, content: &[u8], patch: &str) -> Result<Patched, Failure>;
}
