//! シナリオ JSON を読み、実行ファイルを動かして、終了コードと events と files を比べる試験場。
//!
//! シナリオごとに別の一時ディレクトリ（working tree と、その外のファイル）を作る。
//! シナリオの期待は仕様の写しなので、通らないシナリオは、すべて失敗として扱う。
//! 試験の本体には、ループと if を書かない。確認は関数にして、問題の一覧を返す。

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_domain::ContentHash;
use serde_json::{Map, Value};

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_semantic-agent-schema");
const SCENARIO_COUNT: usize = 119;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// すべてのシナリオが返した標準出力の行。次にすること（`next`）と、AI への指示を、9 つのコマンドの外を指していないか確かめるために集める。
static OUTPUT_LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// コマンドは、この 9 つだけ。
const COMMANDS: [&str; 9] = [
    "describe", "create", "update", "validate", "judge", "render", "history", "improve", "review",
];

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed(Vec<String>),
}

fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios")
}

/// `ディレクトリ/名前` の一覧（辞書順）。fixtures は含めない。
fn names() -> Vec<String> {
    let mut found = Vec::new();
    for directory in fs::read_dir(scenarios_dir()).unwrap() {
        let directory = directory.unwrap().path();
        if !directory.is_dir() || directory.ends_with("fixtures") {
            continue;
        }
        for file in fs::read_dir(&directory).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_some_and(|ext| ext == "json") {
                found.push(format!(
                    "{}/{}",
                    directory.file_name().unwrap().to_string_lossy(),
                    file.file_stem().unwrap().to_string_lossy()
                ));
            }
        }
    }
    found.sort();
    found
}

fn load(name: &str) -> Value {
    let text = fs::read_to_string(scenarios_dir().join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn fixture(name: &str) -> String {
    fs::read_to_string(scenarios_dir().join("fixtures").join(name)).unwrap()
}

/// 一時ディレクトリの組。`work` が working tree、`base` がその外。
struct Sandbox {
    base: PathBuf,
    work: PathBuf,
}

impl Sandbox {
    fn new(name: &str, with_git: bool) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "scenario-{}-{}-{number}",
            name.replace('/', "-"),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let work = base.join("work");
        fs::create_dir_all(&work).unwrap();
        let sandbox = Self { base, work };
        if with_git {
            sandbox.git_init();
        }
        sandbox
    }

    fn git_init(&self) {
        let status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&self.work)
            .env("GIT_CEILING_DIRECTORIES", &self.base)
            .status()
            .expect("git を起動できない");
        assert!(status.success());
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn write_file(root: &Path, path: &str, content: &str) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, content).unwrap();
}

/// シナリオの files の値を、ファイルの内容にする。`$fixture` はフィクスチャの中身。
fn content_of(value: &Value) -> String {
    match value.get("$fixture").and_then(Value::as_str) {
        Some(name) => fixture(name),
        None => serde_json::to_string_pretty(value).unwrap(),
    }
}

fn write_all(root: &Path, files: &Map<String, Value>) {
    files
        .iter()
        .for_each(|(path, value)| write_file(root, path, &content_of(value)));
}

fn object(value: &Value, key: &str) -> Map<String, Value> {
    value
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// 初期のファイル ・ 外のファイル ・ リンク ・ 生の文字列のファイルを置く。
fn arrange(sandbox: &Sandbox, scenario: &Value) {
    write_all(&sandbox.work, &object(scenario, "files"));
    write_all(&sandbox.base, &object(scenario, "outside"));
    for (path, text) in object(scenario, "raw") {
        write_file(&sandbox.work, &path, text.as_str().unwrap());
    }
    for (path, target) in object(scenario, "links") {
        link(&sandbox.work.join(path), target.as_str().unwrap());
    }
}

#[cfg(unix)]
fn link(at: &Path, target: &str) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[cfg(windows)]
fn link(at: &Path, target: &str) {
    // Windows は、ディレクトリへのリンクとファイルへのリンクを分ける。リンクの先は、リンクのある場所からの相対
    let destination = at.parent().map(|parent| parent.join(target));
    // リンクの先は、Windows では `\` 区切りで書かないと解決できない（`/` だと、リンクが壊れる）
    let native = target.replace('/', "\\");
    if destination.is_some_and(|path| path.is_dir()) {
        std::os::windows::fs::symlink_dir(&native, at).unwrap();
    } else {
        std::os::windows::fs::symlink_file(&native, at).unwrap();
    }
}

/// 引数の中の `{sha256 <path>}` を、そのファイルの内容のハッシュにする。
fn expand(root: &Path, argument: &str) -> String {
    let mut text = argument.to_owned();
    while let Some(start) = text.find("{sha256 ") {
        let end = start + text[start..].find('}').unwrap();
        let path = text[start + 8..end].to_owned();
        let hash = ContentHash::of(&fs::read(root.join(path)).unwrap());
        text.replace_range(start..=end, hash.as_str());
    }
    text
}

/// 標準入力の内容。`stdinFixture` はフィクスチャの中身、`stdin` は文字列そのまま。
fn stdin_of(step: &Value) -> String {
    match step.get("stdinFixture").and_then(Value::as_str) {
        Some(name) => fixture(name),
        None => step
            .get("stdin")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    }
}

struct Run {
    exit: Option<i32>,
    lines: Vec<String>,
    stderr: String,
}

fn execute(sandbox: &Sandbox, step: &Value) -> Run {
    let args: Vec<String> = step["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| expand(&sandbox.work, arg.as_str().unwrap()))
        .collect();
    let mut child = Command::new(EXECUTABLE)
        .args(&args)
        .current_dir(&sandbox.work)
        .env("GIT_CEILING_DIRECTORIES", &sandbox.base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = expand(&sandbox.work, &stdin_of(step));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    OUTPUT_LINES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .extend(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned),
        );
    Run {
        exit: output.status.code(),
        lines: String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// 期待の値の中の `$sha256`（そのファイルの内容のハッシュ）を解決する。
fn resolve(root: &Path, expected: &Value) -> Value {
    match expected {
        Value::Object(map) => match map.get("$sha256").and_then(Value::as_str) {
            Some(path) => Value::String(
                ContentHash::of(&fs::read(root.join(path)).unwrap())
                    .as_str()
                    .to_owned(),
            ),
            None => Value::Object(
                map.iter()
                    .map(|(key, value)| (key.clone(), resolve(root, value)))
                    .collect(),
            ),
        },
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve(root, item)).collect()),
        other => other.clone(),
    }
}

/// 文字列の期待。`$prefix` は先頭の一致、`$contains` は含まれる文字列の一覧（すべて含む）。
/// この2つのキーだけを持つオブジェクトが、文字列の期待である。
fn text_agrees(map: &Map<String, Value>, text: &str) -> bool {
    let prefix = map
        .get("$prefix")
        .and_then(Value::as_str)
        .is_none_or(|prefix| text.starts_with(prefix));
    let contained = map
        .get("$contains")
        .and_then(Value::as_array)
        .is_none_or(|parts| {
            parts
                .iter()
                .all(|part| text.contains(part.as_str().unwrap_or_default()))
        });
    prefix && contained
}

fn is_text_expectation(map: &Map<String, Value>) -> bool {
    !map.is_empty() && map.keys().all(|key| key == "$prefix" || key == "$contains")
}

/// 期待の値と実際の値が合うか。`{"$prefix": s, "$contains": [s, ...]}` は文字列の期待。
fn agrees(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(map), Value::String(text)) if is_text_expectation(map) => {
            text_agrees(map, text)
        }
        (Value::Object(want), Value::Object(got)) => {
            want.len() == got.len()
                && want
                    .iter()
                    .all(|(key, value)| got.get(key).is_some_and(|other| agrees(value, other)))
        }
        (Value::Array(want), Value::Array(got)) => {
            want.len() == got.len() && want.iter().zip(got).all(|(w, g)| agrees(w, g))
        }
        _ => expected == actual,
    }
}

/// 1件のイベントと、期待（JSON Pointer → 値）の違い。
fn event_differences(root: &Path, expected: &Value, actual: &Value) -> Vec<String> {
    expected
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(pointer, want)| {
            let want = resolve(root, want);
            match actual.pointer(pointer) {
                Some(got) if agrees(&want, got) => None,
                Some(got) => Some(format!("{pointer}: 期待 {want} ／ 実際 {got}")),
                None => Some(format!("{pointer}: 期待 {want} ／ 実際は無い")),
            }
        })
        .collect()
}

fn events_differences(root: &Path, step: &Value, run: &Run) -> Vec<String> {
    let expected = step["events"].as_array().unwrap();
    let count = (expected.len() != run.lines.len()).then(|| {
        format!(
            "イベントの件数: 期待 {} ／ 実際 {}（stdout {:?}）",
            expected.len(),
            run.lines.len(),
            run.lines
        )
    });
    let each = expected
        .iter()
        .zip(&run.lines)
        .enumerate()
        .flat_map(
            |(index, (want, line))| match serde_json::from_str::<Value>(line) {
                Ok(got) => event_differences(root, want, &got)
                    .into_iter()
                    .map(|diff| format!("イベント{index} {diff}"))
                    .collect(),
                Err(error) => vec![format!("イベント{index} が JSON でない（{error}）: {line}")],
            },
        );
    count.into_iter().chain(each).collect()
}

fn files_differences(root: &Path, step: &Value) -> Vec<String> {
    object(step, "files")
        .iter()
        .filter_map(|(path, want)| {
            let got = fs::read_to_string(root.join(path)).ok();
            let want = want.as_str();
            (got.as_deref() != want)
                .then(|| format!("ファイル {path}: 期待 {want:?} ／ 実際 {got:?}"))
        })
        .collect()
}

/// 実行の前に、シナリオが言うファイルの書き込みと削除をする。
fn prepare_step(root: &Path, step: &Value) {
    write_all(root, &object(step, "write"));
    step.get("remove")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .for_each(|path| fs::remove_file(root.join(path.as_str().unwrap())).unwrap());
}

/// 含まれるべき文字列が、ファイルに無い所。`filesContain` は、path → 含まれる文字列の一覧。
fn contained_differences(root: &Path, step: &Value) -> Vec<String> {
    object(step, "filesContain")
        .iter()
        .flat_map(|(path, parts)| {
            let text = fs::read_to_string(root.join(path)).unwrap_or_default();
            parts
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|part| !text.contains(part))
                .map(|part| format!("ファイル {path} に {part:?} が含まれない"))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// 実行の前に、シナリオが言うコミットをする。`commit` の値はコミットのメッセージで、working tree のすべてをコミットする。
/// 引数（`args`）の無いステップは、このコミットだけを行う。
fn commit_all(root: &Path, base: &Path, message: &str) {
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(root)
            .env("GIT_CEILING_DIRECTORIES", base)
            .stdout(Stdio::null())
            .status()
            .expect("git を起動できない");
        assert!(status.success(), "git {args:?} の失敗");
    };
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", message]);
}

fn step_differences(sandbox: &Sandbox, index: usize, step: &Value) -> Vec<String> {
    prepare_step(&sandbox.work, step);
    if let Some(message) = step.get("commit").and_then(Value::as_str) {
        commit_all(&sandbox.work, &sandbox.base, message);
    }
    if step.get("args").is_none() {
        return Vec::new();
    }
    let run = execute(sandbox, step);
    let expected_exit = step["exit"].as_i64().and_then(|n| i32::try_from(n).ok());
    let exit = (run.exit != expected_exit).then(|| {
        format!(
            "終了コード: 期待 {expected_exit:?} ／ 実際 {:?}（stderr {:?}）",
            run.exit, run.stderr
        )
    });
    exit.into_iter()
        .chain(events_differences(&sandbox.work, step, &run))
        .chain(files_differences(&sandbox.work, step))
        .chain(contained_differences(&sandbox.work, step))
        .map(|diff| format!("step {index}: {diff}"))
        .collect()
}

/// シナリオの前提の操作。`setup` の各操作を、確かめずに実行する（終了コードが 0 でなければ、シナリオの記述の誤り）。
/// Concrete を先に判定済みにしておく、のように、シナリオが見たい流れの手前を作るために使う。操作の通し番号は進む。
fn run_setup(sandbox: &Sandbox, scenario: &Value) {
    scenario
        .get("setup")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .for_each(|step| {
            let run = execute(sandbox, step);
            assert_eq!(run.exit, Some(0), "setup の失敗: {:?}", run.lines);
        });
}

fn run_scenario(name: &str) -> Outcome {
    let scenario = load(name);
    let with_git = scenario.get("git").and_then(Value::as_bool) != Some(false);
    let sandbox = Sandbox::new(name, with_git);
    arrange(&sandbox, &scenario);
    run_setup(&sandbox, &scenario);
    let differences: Vec<String> = scenario["steps"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .flat_map(|(index, step)| step_differences(&sandbox, index, step))
        .collect();
    if differences.is_empty() {
        Outcome::Passed
    } else {
        Outcome::Failed(differences)
    }
}

fn run_all() -> BTreeMap<String, Outcome> {
    let names = names();
    std::thread::scope(|scope| {
        let handles: Vec<_> = names
            .iter()
            .map(|name| scope.spawn(|| (name.clone(), run_scenario(name))))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    })
}

fn count(outcomes: &BTreeMap<String, Outcome>, wanted: impl Fn(&str, &Outcome) -> bool) -> usize {
    outcomes
        .iter()
        .filter(|(name, outcome)| wanted(name, outcome))
        .count()
}

fn directory_of(name: &str) -> &str {
    name.split('/').next().unwrap_or_default()
}

/// ディレクトリごとの件数の表。
fn summary(outcomes: &BTreeMap<String, Outcome>) -> String {
    let directories: std::collections::BTreeSet<&str> =
        outcomes.keys().map(|name| directory_of(name)).collect();
    directories
        .iter()
        .map(|directory| {
            let here = |name: &str| directory_of(name) == *directory;
            let passed = count(outcomes, |n, o| here(n) && *o == Outcome::Passed);
            let failed = count(outcomes, |n, o| here(n) && matches!(o, Outcome::Failed(_)));
            format!("{directory:9} 通る {passed} ・ 失敗 {failed}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 失敗したシナリオすべての差。
fn failures(outcomes: &BTreeMap<String, Outcome>) -> Vec<String> {
    outcomes
        .iter()
        .filter_map(|(name, outcome)| match outcome {
            Outcome::Failed(differences) => {
                Some(format!("[{name}]\n  {}", differences.join("\n  ")))
            }
            Outcome::Passed => None,
        })
        .collect()
}

/// イベントの文字列（`next` ・ `instruction` ・ `text`）が指すコマンド（`semantic-agent-schema <コマンド>`）のうち、9 つの外のもの。
/// `--help` のようなフラグは、コマンドでなく、一覧の呼び出しなので数えない。
fn commands_outside(lines: &[String]) -> Vec<String> {
    const PROGRAM: &str = "semantic-agent-schema ";
    lines
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .flat_map(|event| {
            ["next", "instruction", "text"]
                .iter()
                .filter_map(|key| event.get(*key).and_then(Value::as_str).map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .flat_map(|text| {
            text.match_indices(PROGRAM)
                .map(|(at, _)| {
                    text[at + PROGRAM.len()..]
                        .split(|c: char| c.is_whitespace() || c == '`' || c == '\'')
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
                .collect::<Vec<_>>()
        })
        .filter(|word| !word.starts_with("--") && !COMMANDS.contains(&word.as_str()))
        .collect()
}

#[test]
fn どのイベントの_next_も_instruction_も_text_も_9_つのコマンドの外を指さない() {
    let outcomes = run_all();
    assert_eq!(outcomes.len(), SCENARIO_COUNT);
    let lines = OUTPUT_LINES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert!(lines.len() > 100, "集めた行が少ない: {}", lines.len());
    assert_eq!(commands_outside(&lines), Vec::<String>::new());
}

#[test]
fn 外のコマンドを指す文字列を見つける() {
    let lines = vec![
        r#"{"event":"rejected","next":"semantic-agent-schema semantic update a.json"}"#.to_owned(),
        r#"{"event":"described","text":"実行する\n\n```sh\nsemantic-agent-schema log --limit 1\n```"}"#.to_owned(),
        r#"{"event":"rejected","next":"semantic-agent-schema --help"}"#.to_owned(),
        r#"{"event":"rejected","next":"semantic-agent-schema update a.json"}"#.to_owned(),
    ];
    assert_eq!(commands_outside(&lines), vec!["semantic", "log"]);
}

#[test]
fn シナリオを実行して比べる() {
    let outcomes = run_all();
    eprintln!("シナリオ {} 件\n{}", outcomes.len(), summary(&outcomes));
    assert_eq!(outcomes.len(), SCENARIO_COUNT);
    let failed = failures(&outcomes);
    assert!(
        failed.is_empty(),
        "失敗したシナリオ:\n{}",
        failed.join("\n")
    );
}
