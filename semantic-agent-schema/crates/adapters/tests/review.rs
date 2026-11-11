//! history と review の試験（代役を使わない）。実物の git ・ SQLite ・ ファイルで通す。
//! 同じ入力から同じ HTML（バイト列）になることと、記録を変えないことを確かめる。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_adapters::compose::{locate, run};
use semantic_agent_schema_adapters::outbound::recordstore::RecordStore;
use semantic_agent_schema_adapters::output::Output;
use semantic_agent_schema_application::ports::{Records, Validator};
use semantic_agent_schema_domain::ids;
use serde_json::Value;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const MEMO_SCHEMA: &str = include_str!("scenarios/fixtures/memo.schema.json");
const MEMO_CONCRETE_JUDGMENTS: &str =
    include_str!("scenarios/fixtures/memo.concrete-judgments.json");
const DESIGN_SYSTEM: &str = include_str!("scenarios/fixtures/review-design.system.json");
const DESIGN_TOKENS: &str = include_str!("scenarios/fixtures/review-design.tokens.json");
const MEMO_TEMPLATE: &str = include_str!("scenarios/fixtures/review-memo.html");

/// 試験ごとの一時の git リポジトリ。落とすときに消す。
struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("review-{}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let repository = Self(dir.canonicalize().unwrap());
        repository.git(&["init", "-q"]);
        repository.write("schemas/memo.json", MEMO_SCHEMA);
        repository.write("design/system.json", DESIGN_SYSTEM);
        repository.write("design/system.tokens.json", DESIGN_TOKENS);
        repository.write("design/templates/memo.html", MEMO_TEMPLATE);
        repository
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.0)
            .status()
            .expect("git を起動できない");
        assert!(status.success(), "git {args:?}");
    }

    fn write(&self, path: &str, content: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }

    /// コマンドを実行して、出た行を JSON の値にして返す。
    fn run(&self, args: &[&str], stdin: &str) -> Vec<Value> {
        let argv: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let mut buffer: Vec<u8> = Vec::new();
        run(
            &argv,
            &self.0,
            &mut stdin.as_bytes(),
            &mut Output::new(&mut buffer),
        );
        String::from_utf8(buffer)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// 記録の操作の数。
    fn operation_count(&self) -> usize {
        let records = RecordStore::open(&locate(&self.0).unwrap().records_file).unwrap();
        records.list_operations(&[], &[], None).unwrap().len()
    }

    /// メモを作り、判定して、コミットし、更新して、判定する。
    fn prepare(&self) {
        let concrete = MEMO_CONCRETE_JUDGMENTS.replace(
            "{sha256 schemas/memo.json}",
            semantic_agent_schema_domain::ContentHash::of(MEMO_SCHEMA.as_bytes()).as_str(),
        );
        self.run(
            &[
                "judge",
                "schemas/memo.json",
                "--schemas",
                "schemas",
                "--judgments",
                "-",
            ],
            &concrete,
        );
        self.run(
            &[
                "create",
                "memo.json",
                "--schemas",
                "schemas",
                "--json",
                r#"{"$schema":"urn:example:memo:v1","title":"定例会議"}"#,
                "--reason",
                "メモを作る",
            ],
            "",
        );
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "メモを作る"]);
        self.run(
            &[
                "update",
                "memo.json",
                "--schemas",
                "schemas",
                "--patch",
                r#"[{"op":"replace","path":"/title","value":"週次会議","reason":"週次になった"}]"#,
            ],
            "",
        );
    }

    fn review(&self, out: &str) -> Vec<Value> {
        self.run(
            &[
                "review",
                "memo.json",
                "--schemas",
                "schemas",
                "--design-system",
                "design/system.json",
                "--out",
                out,
            ],
            "",
        )
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn 同じコミット_記録_ファイルから_同じ_html_のバイト列になる() {
    let repository = Repository::new();
    repository.prepare();
    repository.review("first");
    repository.review("second");
    assert_eq!(
        repository.read("first/memo.html"),
        repository.read("second/memo.html")
    );
}

#[test]
fn review_は記録を変えない() {
    let repository = Repository::new();
    repository.prepare();
    let before = repository.operation_count();
    repository.review("site");
    assert_eq!(repository.operation_count(), before);
}

#[test]
fn history_は記録を変えない() {
    let repository = Repository::new();
    repository.prepare();
    let before = repository.operation_count();
    repository.run(&["history"], "");
    assert_eq!(repository.operation_count(), before);
}

#[test]
fn review_は文書を変えない() {
    let repository = Repository::new();
    repository.prepare();
    let before = repository.read("memo.json");
    repository.review("site");
    assert_eq!(repository.read("memo.json"), before);
}

#[test]
fn 記録のファイルが無いとき_history_も_review_も記録のファイルを作らない() {
    let repository = Repository::new();
    repository.write(
        "memo.json",
        "{\"$schema\":\"urn:example:memo:v1\",\"title\":\"定例会議\"}\n",
    );
    repository.run(&["history"], "");
    repository.review("site");
    assert!(!repository.exists(".git/semantic-agent-schema/records.sqlite"));
}

#[test]
fn 記録のファイルが無いとき_review_は全部の位置を記録に無いとして描く() {
    let repository = Repository::new();
    repository.write(
        "memo.json",
        "{\"$schema\":\"urn:example:memo:v1\",\"title\":\"定例会議\"}\n",
    );
    let events = repository.review("site");
    assert_eq!(events[0]["counts"]["unrecorded"], serde_json::json!(3));
}

#[test]
fn history_と_review_の出力は_event_schema_json_に通る() {
    let repository = Repository::new();
    repository.prepare();
    let mut events = repository.run(&["history"], "");
    events.extend(repository.review("site"));
    let check = semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck::new(Vec::new())
        .unwrap();
    let problems: Vec<String> = events
        .iter()
        .flat_map(|event| {
            let document = semantic_agent_schema_domain::Document::new(
                semantic_agent_schema_domain::Path::new("event.json").unwrap(),
                event.to_string().into_bytes(),
            );
            check
                .check(ids::EVENT, &document)
                .unwrap()
                .into_iter()
                .map(|violation| {
                    format!("{} {}", violation.instance_location(), violation.message())
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn concrete_の_review_も_同じ入力から同じ_html_のバイト列になる() {
    let repository = Repository::new();
    repository.prepare();
    repository.git(&["add", "-A"]);
    repository.git(&["commit", "-q", "-m", "更新"]);
    repository.run(
        &[
            "update", "schemas/memo.json", "--schemas", "schemas", "--patch",
            r#"[{"op":"replace","path":"/properties/title/x-prompt/rules/0/rule","value":"40 文字以内で書く","reason":"上限を緩める"}]"#,
        ],
        "",
    );
    let review = |out: &str| {
        repository.run(
            &[
                "review",
                "schemas/memo.json",
                "--schemas",
                "schemas",
                "--design-system",
                "design/system.json",
                "--out",
                out,
            ],
            "",
        )
    };
    let events = review("first");
    review("second");
    assert_eq!(
        (
            events[0]["event"].clone(),
            repository.read("first/schemas/memo.html")
                == repository.read("second/schemas/memo.html")
        ),
        (serde_json::json!("reviewed"), true)
    );
}
