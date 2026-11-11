//! 書く操作の試験が共有する道具。一時ディレクトリ。Documents ・ Patcher ・ Clock は adapters の実物を使う。

#![allow(dead_code, reason = "試験の実行ファイルごとに使う道具が違う")]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_adapters::outbound::documents::FsDocuments;
use semantic_agent_schema_adapters::outbound::prompt_texts::MarkdownTexts;
use semantic_agent_schema_adapters::outbound::recordstore::RecordStore;
use semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck;
use semantic_agent_schema_adapters::outbound::write_lock::FileWriteLock;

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
    pub fn judgment_rows(&self) -> i64 {
        rusqlite::Connection::open(self.0.join("records.sqlite"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM judgments", [], |row| row.get(0))
            .unwrap()
    }

    /// 書く操作のロック。ロックファイルは、この一時ディレクトリの中に置く。
    pub fn lock(&self) -> FileWriteLock {
        FileWriteLock::new(self.0.join("write.lock"))
    }

    pub fn schemas(&self) -> SchemaCheck {
        SchemaCheck::from_directory(&self.0.join("schemas")).unwrap()
    }

    pub fn texts(&self) -> MarkdownTexts {
        MarkdownTexts::new().unwrap()
    }

    pub fn documents(&self) -> FsDocuments {
        FsDocuments::new(self.0.clone())
    }

    /// 作業ツリーの根。
    pub fn root(&self) -> &std::path::Path {
        &self.0
    }

    pub fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.0.join(name)).ok()
    }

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

/// 成り立たなかった条件の名前の一覧。
pub fn unmet(conditions: &[(&str, bool)]) -> Vec<String> {
    conditions
        .iter()
        .filter(|(_, held)| !held)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}
