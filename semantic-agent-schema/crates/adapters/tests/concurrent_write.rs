//! 同じ path を同時に更新する 2 つのプロセスの試験。代役を使わない（実際のファイル ・ 実際の SQLite ・ 実際のロック）。
//! 子のプロセスは、この試験の実行ファイル自身を起こす（`child_` で始まる `#[ignore]` の試験が子の本体）。
//! 順序は、時間でなく入出力で決める。子は、最初に文書を読んだ所で 1 行出して止まり、標準入力が閉じられたら進む。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use common::{TestDir, unmet};
use semantic_agent_schema_adapters::outbound::clock::SystemClock;
use semantic_agent_schema_adapters::outbound::documents::FsDocuments;
use semantic_agent_schema_adapters::outbound::patcher::JsonPatcher;
use semantic_agent_schema_adapters::outbound::prompt_texts::MarkdownTexts;
use semantic_agent_schema_adapters::outbound::recordstore::RecordStore;
use semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck;
use semantic_agent_schema_adapters::outbound::write_lock::FileWriteLock;
use semantic_agent_schema_application::ports::{Documents, Records};
use semantic_agent_schema_application::{
    CreateInput, NextCommands, Surface, UpdateInput, create, unconfirmed_intent_failures, update,
};
use semantic_agent_schema_domain::{Failure, Path as DocPath, Reason};

const DIRECTORY: &str = "CONCURRENT_TEST_DIRECTORY";
const PATCH: &str = "CONCURRENT_TEST_PATCH";

const CONTENT: &str = "{\n  \"$schema\": \"urn:example:memo:v1\",\n  \"title\": \"定例会議\"\n}\n";
const TITLE_PATCH: &str =
    r#"[{"op": "replace", "path": "/title", "value": "週次会議", "reason": "週次になった"}]"#;
const STATUS_PATCH: &str =
    r#"[{"op": "add", "path": "/status", "value": "approved", "reason": "承認された"}]"#;

fn next_commands() -> NextCommands {
    NextCommands {
        schema_directories: vec!["schemas".to_owned()],
        surface: Surface::Cli,
    }
}

fn memo_path() -> DocPath {
    DocPath::new("memo.json").unwrap()
}

/// 最初に文書を読んだ所で 1 行出し、標準入力が閉じられるまで止まる Documents。2 回目からは止まらない。
struct PausingDocuments {
    inner: FsDocuments,
    paused: AtomicBool,
}

impl Documents for PausingDocuments {
    fn read(&self, path: &DocPath) -> Result<Option<Vec<u8>>, Failure> {
        let content = self.inner.read(path)?;
        if !self.paused.swap(true, Ordering::SeqCst) {
            println!("paused");
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
        }
        Ok(content)
    }

    fn write_temporary(&mut self, path: &DocPath, content: &[u8]) -> Result<(), Failure> {
        self.inner.write_temporary(path, content)
    }

    fn sync_temporary(&mut self, path: &DocPath) -> Result<(), Failure> {
        self.inner.sync_temporary(path)
    }

    fn rename_temporary(&mut self, path: &DocPath) -> Result<(), Failure> {
        self.inner.rename_temporary(path)
    }

    fn remove_temporary(&mut self, path: &DocPath) -> Result<(), Failure> {
        self.inner.remove_temporary(path)
    }
}

/// 子の本体。memo.json を、渡された差分で更新し、結果を 1 行で出す。
#[test]
#[ignore = "同じ path を同時に更新する試験が、子として起動する"]
fn child_update() {
    let root = PathBuf::from(std::env::var(DIRECTORY).unwrap());
    let patch = std::env::var(PATCH).unwrap();
    let schemas = SchemaCheck::from_directory(&root.join("schemas")).unwrap();
    let mut documents = PausingDocuments {
        inner: FsDocuments::new(root.clone()),
        paused: AtomicBool::new(false),
    };
    let mut records = RecordStore::open(&root.join("records.sqlite")).unwrap();
    let result = update(
        &FileWriteLock::new(root.join("write.lock")),
        &mut documents,
        &schemas,
        &schemas,
        &MarkdownTexts::new().unwrap(),
        &JsonPatcher,
        &mut records,
        &SystemClock,
        UpdateInput {
            path: memo_path(),
            patch,
            concrete_path: None,
            next_commands: next_commands(),
        },
    );
    match result {
        Ok(_) => println!("result ok"),
        Err(failure) => println!("result {}", failure.code().as_str()),
    }
}

/// 起こした子。標準入力を閉じるまで、子は文書を読んだ所で止まっている。
struct Writer {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: BufReader<std::process::ChildStdout>,
}

impl Writer {
    fn start(root: &Path, patch: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "child_update",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(DIRECTORY, root)
            .env(PATCH, patch)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let lines = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            lines,
        }
    }

    /// 試験の実行ファイルは行頭に `test … ... ` を出すので、`marker` を含む行まで読む。
    fn wait_for(&mut self, marker: &str) -> String {
        let mut line = String::new();
        while !line.contains(marker) {
            line.clear();
            let read = self.lines.read_line(&mut line).unwrap();
            assert_ne!(read, 0, "子が {marker} を出さずに終わった");
        }
        line.split_once(marker).unwrap().1.trim().to_owned()
    }

    /// 子を進めて、結果の 1 行（`ok` か失敗の code）を受け取り、終わるのを待つ。
    fn release(&mut self) -> String {
        drop(self.stdin.take());
        let result = self.wait_for("result ");
        self.child.wait().unwrap();
        result
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// 同じ文書を、両方が読んだあとに、1 つずつ進める。結果の組（先に進めた子 ・ 後に進めた子）を返す。
fn race(dir: &TestDir) -> (String, String) {
    let mut first = Writer::start(dir.root(), TITLE_PATCH);
    let mut second = Writer::start(dir.root(), STATUS_PATCH);
    first.wait_for("paused");
    second.wait_for("paused");
    let first_result = first.release();
    let second_result = second.release();
    (first_result, second_result)
}

fn create_memo(dir: &TestDir) {
    create(
        &FileWriteLock::new(dir.root().join("write.lock")),
        &mut dir.documents(),
        &dir.schemas(),
        &dir.schemas(),
        &dir.texts(),
        &mut dir.records(),
        &SystemClock,
        CreateInput {
            path: memo_path(),
            content: CONTENT.as_bytes().to_vec(),
            reason: Reason::new("メモを作る"),
            concrete_path: None,
            next_commands: next_commands(),
        },
    )
    .unwrap();
}

#[test]
fn 二つのプロセスが同じ_path_を更新しても_失われた更新も確定の無い意図も無い() {
    let dir = TestDir::new("concurrent-write");
    create_memo(&dir);
    let (first, second) = race(&dir);
    let document = dir.read("memo.json").unwrap_or_default();
    let records = dir.records();
    let ids: Vec<String> = records
        .list_operations(&[], &[], None)
        .unwrap()
        .iter()
        .map(|operation| operation.id.to_string())
        .collect();
    let mut distinct = ids.clone();
    distinct.sort();
    distinct.dedup();
    let problems = unmet(&[
        ("先に進めた更新は成功する", first == "ok"),
        (
            "後に進めた更新は hash_mismatch で断られる",
            second == "hash_mismatch",
        ),
        ("先の更新が失われていない", document.contains("週次会議")),
        (
            "断られた更新は文書を変えない",
            !document.contains("approved"),
        ),
        (
            "確定の無い意図は無い",
            unconfirmed_intent_failures(&records).unwrap().is_empty(),
        ),
        ("操作の id が重ならない", ids.len() == distinct.len()),
    ]);
    assert_eq!(
        problems,
        Vec::<String>::new(),
        "先 {first} ／ 後 {second} ／ 文書 {document} ／ 操作 {ids:?}"
    );
}
