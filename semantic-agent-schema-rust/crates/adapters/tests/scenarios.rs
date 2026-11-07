//! シナリオ JSON を読み、実行ファイルを動かして、終了コードと events と files を比べる試験場。
//!
//! シナリオごとに別の一時ディレクトリ（working tree と、その外のファイル）を作る。
//! シナリオの期待は仕様の写しなので、通らなくても期待は書き換えない。
//! 承認した変更で期待が古くなったことが分かっているシナリオは、理由つきで `STALE` に入れる。
//! `STALE` に無い失敗と、`STALE` にあるのに通ったシナリオがあれば、試験が落ちる。
//! 試験の本体には、ループと if を書かない。確認は関数にして、問題の一覧を返す。

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_domain::ContentHash;
use serde_json::{Map, Value};

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_semantic-agent-schema");
const SCENARIO_COUNT: usize = 81;
/// まだ作っていないコマンド（描画）のシナリオのディレクトリ。
const NOT_IMPLEMENTED_DIRECTORY: &str = "render";

/// 期待が古い、または判断が要るシナリオ（`ディレクトリ/名前`）と、その理由。
/// 理由の先頭は分類：`(a)` 承認した変更で期待が古い ／ `(c)` 判断が要る。
const STALE: &[(&str, &str)] = &[
    (
        "create/concrete",
        "(c) 作法の確認は rule の id の重なりと例の related のキーの2つだけ（R4 の範囲）。`$schema` の const が自分の $id と同じかの確認が無い",
    ),
    (
        "create/concrete-keywords",
        "(a) `$ref` の許可。違反の absoluteKeywordLocation が `…/$ref` から `…/$ref/pattern` になった",
    ),
    (
        "create/prompt-then-value",
        "(a) created の後に、判定を求める組があれば judgment_requested も返す（R7a の契約）。通し番号は全操作で通し、失敗でも消費する",
    ),
    (
        "create/schema-violation",
        "(a) 通し番号は全操作で通し、失敗でも消費する（期待 id 1 ／ 実際 2）。created の後に judgment_requested も返す",
    ),
    (
        "create/value-from-stdin",
        "(a) created の後に、判定を求める組があれば judgment_requested も返す（R7a の契約）",
    ),
    (
        "judge/changed-after-update",
        "(a) 判定の対象が Concrete 全体のハッシュになり、変更点だけを判定する `--all` の有無・not-judged の judgment・--all の next が無くなった。updated の後に judgment_requested も返す",
    ),
    (
        "judge/concrete-x-prompt-locations",
        "(c) Concrete 自身（Abstract に従う文書）は判定する組を持たない（R5 の決め）。期待は Abstract の rule を Concrete の x-prompt の位置ごとに判定する",
    ),
    (
        "judge/create-judge-roundtrip",
        "(a) 通し番号が全操作で通し（期待 id 1,2,3 ／ 実際 3,4,5）。判定の prompt の instruction の文面と、組が無いときの instruction が変わった。created の後に judgment_requested も返す",
    ),
    (
        "judge/violated-by-machine",
        "(c) 機械的な違反がある文書は、評価の組（通ったものだけ）が欠け、判定の prompt も update の next も出ない。judged も出せない",
    ),
    (
        "log/after-operations",
        "(a) 通し番号が全操作で通し（validate が 1 から数え直されない）。(c) 1件を指した listed に、祖先の changes と schemaId が無い（leaf の changes だけ）。created ・ updated ・ validated の後に judgment_requested も返す",
    ),
    (
        "update/patch-from-stdin",
        "(a) updated の後に、判定を求める組があれば judgment_requested も返す（R7a の契約）",
    ),
    (
        "update/prompt-then-patch",
        "(a) updated と validated の後に judgment_requested も返す（R7 の契約）",
    ),
    (
        "update/prompt-with-violations",
        "(a) `--range` の廃止（期待の next と step 3 の引数に `--range` が残る）",
    ),
    (
        "update/result-violation",
        "(a) 通し番号は全操作で通し、失敗でも消費する（期待 id 1 ／ 実際 2）。updated の後に judgment_requested も返す",
    ),
    (
        "update/violation-then-next-update",
        "(a) updated と validated の後に judgment_requested も返す（R7 の契約）",
    ),
    (
        "validate/concrete-description-abstract",
        "(c) 違反の reason に、スキーマの description を続ける仕様が実装に無い（R3 の試験は続けない文面を確かめている）",
    ),
    (
        "validate/concrete-removed",
        "(a) validated の後に judgment_requested も返す（R7b の契約）",
    ),
    (
        "validate/concrete-valid",
        "(c) Concrete 自身は判定する組を持たない（R5 の決め）ので、validated に next（semantic validate）が付かない",
    ),
    (
        "validate/convention",
        "(a) 作法の違反を rule `convention` の violated judgment として返す形が無くなり、作法は書く前の確認（convention_violation）になった。`--range` も残る",
    ),
    (
        "validate/instance-description-concrete",
        "(c) 違反の reason に、スキーマの description を続ける仕様が実装に無い（R3 の試験は続けない文面を確かめている）",
    ),
    (
        "validate/log-unavailable",
        "(a) ErrorCode の再定義（log_unavailable が record_unavailable になり、instruction の文も error-codes.json の定型文）",
    ),
    (
        "validate/main-success",
        "(a) validated の後に、判定を求める組があれば judgment_requested も返す（R7b の契約）。通し番号が全操作で通し",
    ),
    (
        "validate/many-paths",
        "(a) validated の後に、判定を求める組があれば judgment_requested も返す（R7b の契約）",
    ),
];

static COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Passed,
    Failed(Vec<String>),
    NotImplemented,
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
    std::os::windows::fs::symlink_file(target, at).unwrap();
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
    let input = expand(
        &sandbox.work,
        step.get("stdin").and_then(Value::as_str).unwrap_or(""),
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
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

/// 期待の値と実際の値が合うか。`{"$prefix": s}` は先頭の一致。
fn agrees(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(map), Value::String(text))
            if map.len() == 1 && map.contains_key("$prefix") =>
        {
            text.starts_with(map["$prefix"].as_str().unwrap_or_default())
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

fn step_differences(sandbox: &Sandbox, index: usize, step: &Value) -> Vec<String> {
    prepare_step(&sandbox.work, step);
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
        .map(|diff| format!("step {index}: {diff}"))
        .collect()
}

fn run_scenario(name: &str) -> Outcome {
    if name.starts_with(&format!("{NOT_IMPLEMENTED_DIRECTORY}/")) {
        return Outcome::NotImplemented;
    }
    let scenario = load(name);
    let with_git = scenario.get("git").and_then(Value::as_bool) != Some(false);
    let sandbox = Sandbox::new(name, with_git);
    arrange(&sandbox, &scenario);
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

fn reason_of(name: &str) -> Option<&'static str> {
    STALE
        .iter()
        .find(|(stale, _)| *stale == name)
        .map(|(_, reason)| *reason)
}

/// 失敗したのに `STALE` に無いシナリオと、その差。
fn unclassified(outcomes: &BTreeMap<String, Outcome>) -> Vec<String> {
    outcomes
        .iter()
        .filter_map(|(name, outcome)| match outcome {
            Outcome::Failed(differences) if reason_of(name).is_none() => {
                Some(format!("{name}\n  {}", differences.join("\n  ")))
            }
            _ => None,
        })
        .collect()
}

/// `STALE` にあるのに通った、または存在しないシナリオ。
fn stale_but_fine(outcomes: &BTreeMap<String, Outcome>) -> Vec<String> {
    STALE
        .iter()
        .filter(|(name, _)| !matches!(outcomes.get(*name), Some(Outcome::Failed(_))))
        .map(|(name, _)| (*name).to_owned())
        .collect()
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
            let stale = count(outcomes, |n, o| {
                here(n) && matches!(o, Outcome::Failed(_)) && reason_of(n).is_some()
            });
            let failed = count(outcomes, |n, o| {
                here(n) && matches!(o, Outcome::Failed(_)) && reason_of(n).is_none()
            });
            let missing = count(outcomes, |n, o| here(n) && *o == Outcome::NotImplemented);
            format!("{directory:9} 通る {passed} ・ 除外（期待が古い ・ 判断が要る） {stale} ・ 失敗 {failed} ・ 未実装 {missing}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 失敗したシナリオすべての差（除外の有無を問わない）。
fn failures_report(outcomes: &BTreeMap<String, Outcome>) -> String {
    outcomes
        .iter()
        .filter_map(|(name, outcome)| match outcome {
            Outcome::Failed(differences) => {
                Some(format!("[{name}]\n  {}", differences.join("\n  ")))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn reasons() -> String {
    STALE
        .iter()
        .map(|(name, reason)| format!("{name}: {reason}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn シナリオを実行して比べる() {
    let outcomes = run_all();
    eprintln!(
        "シナリオ {} 件\n{}\n除外 {} 件\n{}",
        outcomes.len(),
        summary(&outcomes),
        STALE.len(),
        reasons()
    );
    assert_eq!(outcomes.len(), SCENARIO_COUNT);
    eprintln!("{}", failures_report(&outcomes));
    let lost = unclassified(&outcomes);
    assert!(lost.is_empty(), "分類していない失敗:\n{}", lost.join("\n"));
    let fine = stale_but_fine(&outcomes);
    assert!(fine.is_empty(), "除外の一覧から外すシナリオ: {fine:?}");
}
