//! 文書の読み書き（Documents ポートの実装）。working tree の根の下のファイルを使う。
//!
//! 書き込みは、同じディレクトリの一時ファイルへ書く → fsync → 名前の変更の 3 つに分ける。
//! 一時ファイルの名前は、文書のファイル名の後ろに `.tmp` を付けたもの。
//! 名前の変更は `std::fs::rename` で、行き先に文書が在れば置き換える（Unix でも Windows でも）。
//! 読めなければ `file_unreadable`、書けなければ `file_unwritable`。文書が無いことは失敗にしない（`None`）。

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use semantic_agent_schema_application::ports::Documents;
use semantic_agent_schema_domain::{ErrorCode, Failure, Path};

/// ファイルを使う Documents。`root` は working tree の根の絶対パス。
#[derive(Debug, Clone)]
pub struct FsDocuments {
    root: PathBuf,
}

impl FsDocuments {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `/` 区切りの path を、根の下の OS のパスにする。要素ごとに足すので、Windows でも動く。
    fn file(&self, path: &Path) -> PathBuf {
        path.as_str()
            .split('/')
            .fold(self.root.clone(), |resolved, element| {
                resolved.join(element)
            })
    }

    /// 文書と同じディレクトリの一時ファイル。
    fn temporary(&self, path: &Path) -> PathBuf {
        let file = self.file(path);
        let mut name = file.file_name().unwrap_or_default().to_owned();
        name.push(".tmp");
        file.with_file_name(name)
    }
}

fn unreadable(path: &Path, doing: &str, error: &std::io::Error) -> Failure {
    Failure::new(
        ErrorCode::FileUnreadable,
        path.as_str(),
        format!("{path} を{doing}ことができない（{error}）"),
        "path が通常のファイルを指していることと、読む権限を確かめて、同じコマンドをもう一度実行する",
    )
}

fn unwritable(path: &Path, doing: &str, error: &std::io::Error) -> Failure {
    Failure::new(
        ErrorCode::FileUnwritable,
        path.as_str(),
        format!("{path} を{doing}ことができない（{error}）"),
        "path のあるディレクトリの権限と空き容量を確かめて、同じコマンドをもう一度実行する。書きかけのファイルは残っていない",
    )
}

impl Documents for FsDocuments {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        match fs::read(self.file(path)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(unreadable(path, "読む", &error)),
        }
    }

    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure> {
        let target = self.temporary(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| unwritable(path, "置くディレクトリを作る", &error))?;
        }
        fs::write(&target, content).map_err(|error| unwritable(path, "書く", &error))
    }

    fn sync_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        fs::OpenOptions::new()
            .write(true)
            .open(self.temporary(path))
            .and_then(|file| file.sync_all())
            .map_err(|error| unwritable(path, "ディスクへ書き出す", &error))
    }

    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        fs::rename(self.temporary(path), self.file(path))
            .map_err(|error| unwritable(path, "新しい内容に置き換える", &error))
    }

    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        match fs::remove_file(self.temporary(path)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(unwritable(path, "一時ファイルを消す", &error)),
        }
    }
}
