//! シナリオ JSON を読み、実行ファイルを動かして、events を JSON Pointer ごとに比べる試験場。
//! いまは実行ファイルが何もしないので、82件とも「未実装」と数える。

#![expect(
    clippy::unwrap_used,
    reason = "試験の補助関数は、失敗したら試験を落としてよい"
)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const EXECUTABLE: &str = env!("CARGO_BIN_EXE_semantic-agent-schema");
const SCENARIO_COUNT: usize = 82;

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    #[expect(dead_code, reason = "実行ファイルを実装したら使う")]
    Passed,
    Failed(String),
    NotImplemented,
}

fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios")
}

fn collect(dir: &Path, found: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "fixtures") {
                collect(&path, found);
            }
        } else if path.extension().is_some_and(|ext| ext == "json") {
            found.push(path);
        }
    }
}

fn load(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// シナリオ1件を実行する。実行ファイルが実装されるまで、`NotImplemented` を返す。
fn run(scenario: &Value) -> Outcome {
    let steps = scenario.get("steps").and_then(Value::as_array);
    match steps {
        None => Outcome::Failed("steps が配列ではない".to_owned()),
        Some(steps) if steps.is_empty() => Outcome::Failed("steps が空".to_owned()),
        Some(_) => {
            let _ = EXECUTABLE;
            Outcome::NotImplemented
        }
    }
}

#[test]
fn all_scenarios_are_counted_as_not_implemented() {
    let mut paths = Vec::new();
    collect(&scenarios_dir(), &mut paths);
    paths.sort();

    let mut passed = 0;
    let mut failed = Vec::new();
    let mut not_implemented = 0;
    for path in &paths {
        match run(&load(path)) {
            Outcome::Passed => passed += 1,
            Outcome::Failed(reason) => failed.push(format!("{}: {reason}", path.display())),
            Outcome::NotImplemented => not_implemented += 1,
        }
    }
    eprintln!(
        "シナリオ {} 件：成功 {passed} ・ 失敗 {} ・ 未実装 {not_implemented}",
        paths.len(),
        failed.len()
    );

    assert!(failed.is_empty(), "形が壊れたシナリオ: {failed:?}");
    assert_eq!(paths.len(), SCENARIO_COUNT);
    assert_eq!(not_implemented, SCENARIO_COUNT);
}
