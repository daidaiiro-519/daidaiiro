//! 結合（compose）の試験。実物の git（worktree を含む）で、記録の場所を求める。
//! 試験ごとに別の一時ディレクトリを使う。git が無い環境では、試験は失敗する（git を前提にする）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_adapters::compose::{locate, run};
use semantic_agent_schema_adapters::output::Output;
use semantic_agent_schema_domain::ErrorCode;
use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const MEMO_SCHEMA: &str = include_str!("scenarios/fixtures/memo.schema.json");

/// 試験ごとの一時ディレクトリ。落とすときに消す。
struct Temp(PathBuf);

impl Temp {
    fn under(base: &Path, name: &str) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = base.join(format!("{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn new(name: &str) -> Self {
        Self::under(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 比べるためのパスの文字列。Windows の `\\?\` の接頭辞を外し、区切りを `/` にそろえる（git は `/` で返す）。
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .replace('\\', "/")
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .current_dir(dir)
        .status()
        .expect("git を起動できない");
    assert!(status.success(), "git {args:?}");
}

/// 1 回コミットした git のリポジトリ `main` と、その worktree `second`。
fn repository_with_worktree(temp: &Temp) -> (PathBuf, PathBuf) {
    let main = temp.0.join("main");
    fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let second = temp.0.join("second");
    // Windows の canonicalize は `\\?\` で始まる長い形式のパスを返し、git はこれを受け付けない
    let second_text = second.to_str().unwrap();
    let second_text = second_text.strip_prefix(r"\\?\").unwrap_or(second_text);
    git(&main, &["worktree", "add", "-q", second_text]);
    (main, second.canonicalize().unwrap())
}

fn command_output(cwd: &Path, words: &[&str]) -> (u8, Vec<Value>) {
    let argv: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let mut buffer = Vec::new();
    let code = run(
        &argv,
        cwd,
        &mut std::io::empty(),
        &mut Output::new(&mut buffer),
    );
    let lines = String::from_utf8(buffer)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (code, lines)
}

#[test]
fn worktree_をまたいで_同じ記録の場所を求める() {
    let temp = Temp::new("worktree");
    let (main, second) = repository_with_worktree(&temp);
    let first = locate(&main).unwrap();
    let other = locate(&second).unwrap();
    assert_eq!(first.records_file, other.records_file);
    assert_ne!(first.root, other.root);
    assert_eq!(plain(&first.root), plain(&main.canonicalize().unwrap()));
    assert_eq!(plain(&other.root), plain(&second));
}

#[test]
fn 記録は_共通ディレクトリの下に置く() {
    let temp = Temp::new("common");
    let (main, _second) = repository_with_worktree(&temp);
    let workspace = locate(&main).unwrap();
    assert_eq!(
        plain(&workspace.records_file),
        plain(
            &main
                .canonicalize()
                .unwrap()
                .join(".git/semantic-agent-schema/records.sqlite")
        )
    );
}

#[test]
fn 一方の_worktree_で作った操作を_もう一方の_history_で読める() {
    let temp = Temp::new("shared-history");
    let (main, second) = repository_with_worktree(&temp);
    fs::create_dir_all(second.join("schemas")).unwrap();
    fs::write(second.join("schemas/memo.json"), MEMO_SCHEMA).unwrap();
    let created = command_output(
        &second,
        &[
            "create",
            "memo.json",
            "--schemas",
            "schemas",
            "--json",
            "{\"$schema\": \"urn:example:memo:v1\", \"title\": \"定例会議\"}",
            "--reason",
            "メモを作る",
        ],
    );
    let listed = command_output(&main, &["history"]);
    assert_eq!(
        (
            created.0,
            listed.0,
            listed.1[0]["id"].clone(),
            listed.1[0]["path"].clone()
        ),
        (0, 0, Value::from("create:1"), Value::from("memo.json"))
    );
}

#[test]
fn git_の外では_not_in_git() {
    let temp = Temp::under(&std::env::temp_dir(), "outside");
    let failure = locate(&temp.0).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::NotInGit);
}

#[test]
fn help_は_記録のファイルを作らない() {
    let temp = Temp::new("help");
    let (main, _second) = repository_with_worktree(&temp);
    let (code, lines) = command_output(&main, &["--help"]);
    assert_eq!(
        (
            code,
            lines[0]["event"].clone(),
            main.join(".git/semantic-agent-schema").exists()
        ),
        (0, Value::from("help"), false)
    );
}

#[test]
fn 記録を使わない_describe_も_記録のファイルを作らない() {
    let temp = Temp::new("describe");
    let (main, _second) = repository_with_worktree(&temp);
    fs::create_dir_all(main.join("schemas")).unwrap();
    fs::write(main.join("schemas/memo.json"), MEMO_SCHEMA).unwrap();
    let (code, _lines) = command_output(
        &main,
        &[
            "describe",
            "a.json",
            "--schemas",
            "schemas",
            "--schema",
            "urn:example:memo:v1",
        ],
    );
    assert_eq!(
        (code, main.join(".git/semantic-agent-schema").exists()),
        (0, false)
    );
}

/// 大きさだけが 1 TiB の文書（中身は書かない）。見積もりが予算を超える。
fn write_huge_document(path: &Path) {
    let file = fs::File::create(path).unwrap();
    // Windows の NTFS は、疎なファイルの印を付けないと、set_len が実際の領域を確保して、ディスクが足りなくなる
    #[cfg(windows)]
    {
        let status = Command::new("fsutil")
            .args(["sparse", "setflag"])
            .arg(path)
            .status()
            .expect("fsutil を起動できない");
        assert!(status.success(), "fsutil sparse setflag");
    }
    file.set_len(1 << 40).unwrap();
}

#[test]
fn 予算を超える文書は_読む前に_memory_limit_exceeded_で断る() {
    let temp = Temp::new("memory-reject");
    let (main, _second) = repository_with_worktree(&temp);
    write_huge_document(&main.join("huge.json"));
    let (code, lines) = command_output(&main, &["validate", "huge.json", "--schemas", "schemas"]);
    assert_eq!(
        (code, lines[0]["event"].clone(), lines[0]["code"].clone()),
        (
            1,
            Value::from("rejected"),
            Value::from("memory_limit_exceeded")
        )
    );
}

#[test]
fn 予算を超えて断った場合は_記録を作らない() {
    let temp = Temp::new("memory-reject-no-record");
    let (main, _second) = repository_with_worktree(&temp);
    write_huge_document(&main.join("huge.json"));
    command_output(&main, &["validate", "huge.json", "--schemas", "schemas"]);
    assert!(
        !main
            .join(".git/semantic-agent-schema/records.sqlite")
            .exists()
    );
}

#[test]
fn 予算を超える文書が_複数の中に1つでもあれば_断る() {
    let temp = Temp::new("memory-reject-many");
    let (main, _second) = repository_with_worktree(&temp);
    fs::write(main.join("small.json"), "{}").unwrap();
    write_huge_document(&main.join("huge.json"));
    let (code, lines) = command_output(
        &main,
        &[
            "validate",
            "small.json",
            "huge.json",
            "--schemas",
            "schemas",
        ],
    );
    assert_eq!(
        (code, lines[0]["code"].clone()),
        (1, Value::from("memory_limit_exceeded"))
    );
}

#[test]
fn improve_は_操作の記録のファイルのバイト列を変えない() {
    let temp = Temp::new("improve-bytes");
    let work = temp.0.join("work");
    fs::create_dir_all(work.join("schemas")).unwrap();
    git(&work, &["init", "-q"]);
    fs::write(work.join("schemas/memo.json"), MEMO_SCHEMA).unwrap();
    fs::write(
        work.join("memo.json"),
        r#"{"$schema": "urn:example:memo:v1", "title": "定例会議"}"#,
    )
    .unwrap();
    command_output(&work, &["validate", "memo.json", "--schemas", "schemas"]);
    let records = locate(&work).unwrap().records_file;
    let before = fs::read(&records).unwrap();
    let (code, events) = command_output(
        &work,
        &[
            "improve",
            "--schemas",
            "schemas",
            "--schema",
            "urn:example:memo:v1",
        ],
    );
    let after = fs::read(&records).unwrap();
    assert_eq!((code, events.len(), before == after), (0, 1, true));
}
