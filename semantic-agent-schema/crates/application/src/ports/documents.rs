use semantic_agent_schema_domain::{Failure, Path};

/// 文書の読み書き。パスは working tree からの相対で、置き場所の解決は実装が持つ。
/// 書く操作は `&mut self` で、読む操作は `&self` で受ける。
///
/// 書き込みは、一時ファイルへの書き込み → fsync → 名前の変更の 3 つに分ける。
/// 名前の変更の前に落ちても、`path` の文書は書きかけにならない。
pub trait Documents {
    /// `path` の内容を返す。文書が無ければ `None`。
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure>;

    /// `path` の一時ファイルに内容を書く。`path` の文書は変えない。
    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure>;

    /// `path` の一時ファイルを fsync する。
    fn sync_temporary(&mut self, path: &Path) -> Result<(), Failure>;

    /// `path` の一時ファイルの名前を `path` に変える。これが成功すると、文書が新しい内容になる。
    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure>;

    /// `path` の一時ファイルを消す。無ければ何もしない。書き込みに失敗したあとの片付けに使う。
    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure>;
}
