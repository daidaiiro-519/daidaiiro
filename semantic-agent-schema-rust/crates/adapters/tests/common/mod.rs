//! 書く操作の試験が共有する道具。試験の中だけで使う Documents ・ Patcher ・ Clock の実装と、一時ディレクトリ。

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_adapters::recordstore::RecordStore;
use semantic_agent_schema_adapters::schemacheck::SchemaCheck;
use semantic_agent_schema_application::ports::{Clock, Documents, Patched, Patcher};
use semantic_agent_schema_domain::{Change, ErrorCode, Failure, Path, Pointer, Timestamp};
use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub const MEMO_SCHEMA: &str = include_str!("../scenarios/fixtures/memo.schema.json");

/// 試験ごとの一時ディレクトリ。落とすときに消す。作業ツリーの根と、記録と、スキーマの置き場を持つ。
pub struct TestDir(PathBuf);

impl TestDir {
    pub fn new(name: &str) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(dir.join("schemas")).unwrap();
        fs::write(dir.join("schemas/memo.json"), MEMO_SCHEMA).unwrap();
        Self(dir)
    }

    pub fn records(&self) -> RecordStore {
        RecordStore::open(&self.0.join("records.sqlite")).unwrap()
    }

    /// 判定の行の数。
    #[allow(dead_code, reason = "試験の実行ファイルごとに使う道具が違う")]
    pub fn judgment_rows(&self) -> i64 {
        rusqlite::Connection::open(self.0.join("records.sqlite"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM judgments", [], |row| row.get(0))
            .unwrap()
    }

    pub fn schemas(&self) -> SchemaCheck {
        SchemaCheck::from_directory(&self.0.join("schemas")).unwrap()
    }

    pub fn documents(&self) -> FsDocuments {
        FsDocuments {
            root: self.0.clone(),
        }
    }

    pub fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.0.join(name)).ok()
    }

    #[allow(dead_code, reason = "試験の実行ファイルごとに使う道具が違う")]
    pub fn leftovers(&self) -> Vec<String> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn io_failure(path: &Path, doing: &str, error: &std::io::Error) -> Failure {
    Failure::new(
        ErrorCode::FileNotFound,
        path.as_str(),
        format!("{path} を{doing}ことができない（{error}）"),
        "権限と空き容量を確かめて、同じコマンドをもう一度実行する",
    )
}

/// 実際のファイルを使う Documents。試験の中だけで使う簡単な実装。
pub struct FsDocuments {
    root: PathBuf,
}

impl FsDocuments {
    fn file(&self, path: &Path) -> PathBuf {
        self.root.join(path.as_str())
    }

    fn temporary(&self, path: &Path) -> PathBuf {
        self.root.join(format!("{}.tmp", path.as_str()))
    }
}

impl Documents for FsDocuments {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        match fs::read(self.file(path)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_failure(path, "読む", &error)),
        }
    }

    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure> {
        let target = self.temporary(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| io_failure(path, "作る", &error))?;
        }
        fs::write(&target, content).map_err(|error| io_failure(path, "書く", &error))
    }

    fn sync_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        fs::OpenOptions::new()
            .write(true)
            .open(self.temporary(path))
            .and_then(|file| file.sync_all())
            .map_err(|error| io_failure(path, "fsync する", &error))
    }

    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        fs::rename(self.temporary(path), self.file(path))
            .map_err(|error| io_failure(path, "名前を変える", &error))
    }

    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        match fs::remove_file(self.temporary(path)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_failure(path, "消す", &error)),
        }
    }
}

/// replace だけを当てる Patcher。試験の中だけで使う簡単な実装。字下げ 2 文字と末尾の改行にそろえて返す。
#[allow(dead_code, reason = "試験の実行ファイルごとに使う道具が違う")]
pub struct ReplaceOnlyPatcher;

#[allow(dead_code, reason = "試験の実行ファイルごとに使う道具が違う")]
fn not_applicable(message: String) -> Failure {
    Failure::new(
        ErrorCode::PatchNotApplicable,
        "",
        message,
        "差分の path を、文書に在る位置に直す",
    )
}

impl Patcher for ReplaceOnlyPatcher {
    fn apply(&self, content: &[u8], patch: &str) -> Result<Patched, Failure> {
        let mut document: Value = serde_json::from_slice(content)
            .map_err(|error| not_applicable(format!("文書を読めない（{error}）")))?;
        let operations: Vec<Value> = serde_json::from_str(patch)
            .map_err(|error| not_applicable(format!("差分を読めない（{error}）")))?;
        let mut changes = Vec::new();
        for operation in &operations {
            let location = operation["path"].as_str().unwrap_or_default();
            let target = document
                .pointer_mut(location)
                .ok_or_else(|| not_applicable(format!("{location} が文書に無い")))?;
            let before = target.to_string();
            *target = operation["value"].clone();
            let after = target.to_string();
            let pointer = Pointer::new(location)?;
            changes.push(Change::replace(pointer, before, after));
        }
        let mut text = serde_json::to_string_pretty(&document).unwrap();
        text.push('\n');
        Ok(Patched {
            content: text.into_bytes(),
            changes,
        })
    }
}

/// 決めた時刻を返す Clock。
pub struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        Timestamp(1_700_000_000)
    }
}
