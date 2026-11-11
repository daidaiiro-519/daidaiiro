//! 書く操作のロック（WriteLock ポートの実装）。std の `File::lock` で、ロックファイル 1 つの排他ロックを取る。
//! ロックファイルは git の共通ディレクトリの下に置く（リポジトリ単位。worktree をまたいで同じファイルを使う）。
//! ほかの書き手が持っていれば、放されるまで待つ。プロセスが死ねば、OS がロックを外す。

use std::fs::{self, File, OpenOptions};
use std::path::PathBuf;

use semantic_agent_schema_application::ports::WriteLock;
use semantic_agent_schema_domain::{ErrorCode, Failure};

use super::recordstore::{is_read_only, RECORDS_READ_ONLY};

/// ファイルのロックを使う WriteLock。
#[derive(Debug, Clone)]
pub struct FileWriteLock {
    file: PathBuf,
}

impl FileWriteLock {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }
}

/// ロックを持っている間だけ生きる。落とすとファイルを閉じ、ロックが外れる。
#[derive(Debug)]
pub struct FileGuard {
    _file: File,
}

impl WriteLock for FileWriteLock {
    type Guard = FileGuard;

    fn acquire(&self) -> Result<FileGuard, Failure> {
        let unavailable = |error: std::io::Error| {
            Failure::new(
                ErrorCode::FileUnwritable,
                &self.file.display().to_string(),
                format!(
                    "書く操作のロックを取れない（{} ： {error}）",
                    self.file.display()
                ),
                if is_read_only(&error) {
                    RECORDS_READ_ONLY
                } else {
                    "git の共通ディレクトリの書き込み権限を確かめて、同じコマンドをもう一度実行する"
                },
            )
        };
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent).map_err(unavailable)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.file)
            .map_err(unavailable)?;
        file.lock().map_err(unavailable)?;
        Ok(FileGuard { _file: file })
    }
}
