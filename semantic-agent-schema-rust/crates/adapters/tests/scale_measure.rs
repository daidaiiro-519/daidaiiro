//! 規模の測定。通常の `cargo test` では動かさない（`#[ignore]`）。
//! 実行：`cargo test --release -p semantic-agent-schema-adapters --test scale_measure -- --ignored --nocapture --test-threads=1`
//! 実行ファイルは release で測る（debug は評価が遅く、時間の上限を満たせない）。Linux の `/usr/bin/time` が前提。
//! 1 つずつ動かす（並列にすると測定がぶれる）。
//!
//! 文書は、項目の数が 1000 ・ 10000 ・ 100000（およそ 67 KB ・ 690 KB ・ 7 MB）で、形は scale.schema.json
//! （id は整数、label、note は 20 文字）。判定の組は項目の数の 2 倍になる。
//! 7 MB の validate と意味的な検証（semantic validate）が、時間 1 秒以下 ・ メモリの係数（最大 RSS ÷ 入力のバイト数）45 以下。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BINARY: &str = env!("CARGO_BIN_EXE_semantic-agent-schema");

/// 7 MB の文書の、時間の上限（秒）。手元の予算は 1 秒。共有のランナーは遅くばらつくので、
/// 環境変数 `SAS_SCALE_SECONDS_LIMIT` で上げられる（CI は 3 秒）。メモリの係数の上限は変えない。
fn seconds_limit() -> f64 {
    std::env::var("SAS_SCALE_SECONDS_LIMIT")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(1.0)
}

/// メモリの係数（最大 RSS ÷ 入力のバイト数）の上限。
const FACTOR_LIMIT: f64 = 45.0;

/// 項目が `count` 件の文書。
fn document(count: usize) -> String {
    let items: Vec<String> = (0..count)
        .map(|index| {
            format!(
                r#"{{"id": {index}, "label": "項目{index}", "note": "{}"}}"#,
                "n".repeat(20)
            )
        })
        .collect();
    format!(
        r#"{{"$schema": "urn:example:scale:v1", "items": [{}]}}"#,
        items.join(", ")
    )
}

/// git のリポジトリ、スキーマ、文書 `doc.json` を置いた、新しい一時ディレクトリ。
fn workspace(name: &str, text: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("schemas")).unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/schemacheck/scale/schemas");
    for entry in fs::read_dir(fixture).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), dir.join("schemas").join(entry.file_name())).unwrap();
    }
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success()
    );
    fs::write(dir.join("doc.json"), text).unwrap();
    dir
}

/// 測定の結果。
struct Measured {
    seconds: f64,
    kilobytes: u64,
    exit_code: i32,
    output_bytes: usize,
}

/// `/usr/bin/time -f "%e %M"` で、実行ファイルを 1 回動かす。`arguments` は実行ファイルへ渡す引数。
fn run(dir: &Path, arguments: &[&str]) -> Measured {
    let report = dir.join("time.txt");
    let output = Command::new("/usr/bin/time")
        .args(["-f", "%e %M", "-o"])
        .arg(&report)
        .arg(BINARY)
        .args(arguments)
        .args(["doc.json", "--schemas", "schemas"])
        .current_dir(dir)
        .output()
        .expect("/usr/bin/time を起動できない");
    let text = fs::read_to_string(&report).unwrap();
    let last = text.lines().last().unwrap_or("");
    let mut fields = last.split_whitespace();
    Measured {
        seconds: fields.next().and_then(|v| v.parse().ok()).unwrap(),
        kilobytes: fields.next().and_then(|v| v.parse().ok()).unwrap(),
        exit_code: output.status.code().unwrap_or(-1),
        output_bytes: output.stdout.len(),
    }
}

fn factor(measured: &Measured, input_bytes: usize) -> f64 {
    measured.kilobytes as f64 * 1024.0 / input_bytes as f64
}

#[test]
#[ignore = "release の実行ファイルと /usr/bin/time が要る測定。7 MB で 1 秒 ・ 係数 45 を確かめる"]
fn validate_と_semantic_validate_は_7mb_で_1_秒以下_メモリの係数_45_以下() {
    let mut table =
        String::from("項目数 | 入力 | コマンド | 時間(秒) | 最大 RSS(KB) | 係数 | 出力(バイト)\n");
    let mut failures: Vec<String> = Vec::new();
    for count in [1_000, 10_000, 100_000] {
        let text = document(count);
        for (label, arguments) in [
            ("validate", vec!["validate"]),
            ("semantic validate", vec!["semantic", "validate"]),
        ] {
            let dir = workspace(&format!("scale-{count}"), &text);
            let measured = run(&dir, &arguments);
            let ratio = factor(&measured, text.len());
            table.push_str(&format!(
                "{count} | {} KB | {label} | {:.2} | {} | {ratio:.1} | {}\n",
                text.len() / 1000,
                measured.seconds,
                measured.kilobytes,
                measured.output_bytes
            ));
            assert!(
                measured.exit_code == 0,
                "{label}（{count} 項目）が終了コード {} で終わった",
                measured.exit_code
            );
            let _ = fs::remove_dir_all(&dir);
            if count == 100_000 {
                if measured.seconds > seconds_limit() {
                    failures.push(format!(
                        "{label}: {:.2} 秒（上限 {} 秒）",
                        measured.seconds,
                        seconds_limit()
                    ));
                }
                if ratio > FACTOR_LIMIT {
                    failures.push(format!("{label}: 係数 {ratio:.1}（上限 {FACTOR_LIMIT}）"));
                }
            }
        }
    }
    eprintln!("\n{table}");
    assert_eq!(failures, Vec::<String>::new());
}
