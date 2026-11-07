//! メモリの上限つきの測定。通常の `cargo test` では動かさない（`#[ignore]`）。
//! 実行：`cargo test --release -p semantic-agent-schema-adapters --test memory_limit -- --ignored --nocapture --test-threads=1`
//! 上限は `systemd-run --user --scope -p MemoryMax=… -p MemorySwapMax=0`（cgroup v2。Linux の systemd が前提）。
//! スワップを 0 にするのは、上限を超えたとき、遅くなるのでなく OOM kill にするため。
//! 実行ファイルは、release で測る（debug は評価が遅く、測定が長くなる）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const BINARY: &str = env!("CARGO_BIN_EXE_semantic-agent-schema");

/// 測定の結果。
#[derive(Debug)]
struct Measurement {
    oom_kills: u64,
    /// コマンドごとの（終了コード, 標準出力の先頭の rejected の code）。
    results: Vec<(i32, String)>,
    seconds: f64,
}

/// 項目が小さく多い文書（検証で最もメモリを使う形）を、およそ `megabytes` MB で作る。
fn write_document(file: &Path, megabytes: usize) {
    let item = |index: usize| format!(r#"{{"id": {index}, "label": "item{index}", "note": "n"}}"#);
    let count = megabytes * 1_000_000 / (item(100_000).len() + 2);
    let items: Vec<String> = (0..count).map(item).collect();
    fs::write(
        file,
        format!(
            r#"{{"$schema": "urn:example:scale:v1", "items": [{}]}}"#,
            items.join(",")
        ),
    )
    .unwrap();
}

/// git のリポジトリ、スキーマ、`count` 本の `megabytes` MB の文書を置いた一時ディレクトリ。
fn workspace(name: &str, count: usize, megabytes: usize) -> PathBuf {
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
    write_document(&dir.join("doc0.json"), megabytes);
    (1..count).for_each(|index| {
        fs::copy(dir.join("doc0.json"), dir.join(format!("doc{index}.json"))).unwrap();
    });
    dir
}

/// cgroup の上限 `max` の scope の中で、`count` 本の validate を同時に動かす。
fn measure(dir: &Path, count: usize, max: &str) -> Measurement {
    // scope の中で、全部を同時に起動して待ち、終了コードと標準出力を保存し、scope の oom_kill を読む。
    let script = r#"
cd "$1"; bin="$2"; count="$3"
i=0
while [ "$i" -lt "$count" ]; do
  ( "$bin" validate "doc$i.json" --schemas schemas > "out$i.txt" 2> "err$i.txt"; echo $? > "code$i.txt" ) &
  i=$((i + 1))
done
wait
cgroup=$(cut -d: -f3 /proc/self/cgroup)
grep '^oom_kill ' "/sys/fs/cgroup$cgroup/memory.events" > oom.txt
"#;
    let started = Instant::now();
    let status = Command::new("systemd-run")
        .args([
            "--user",
            "--scope",
            "--quiet",
            "-p",
            &format!("MemoryMax={max}"),
            "-p",
            "MemorySwapMax=0",
            "-p",
            "OOMPolicy=continue",
            "sh",
            "-c",
            script,
            "sh",
        ])
        .arg(dir)
        .arg(BINARY)
        .arg(count.to_string())
        .status()
        .expect("systemd-run を起動できない");
    let seconds = started.elapsed().as_secs_f64();
    assert!(status.success(), "scope の中の sh が失敗した: {status}");
    let oom_kills = fs::read_to_string(dir.join("oom.txt"))
        .unwrap()
        .trim_start_matches("oom_kill ")
        .trim()
        .parse()
        .unwrap();
    let results = (0..count).map(|index| result_of(dir, index)).collect();
    Measurement {
        oom_kills,
        results,
        seconds,
    }
}

fn result_of(dir: &Path, index: usize) -> (i32, String) {
    let code = fs::read_to_string(dir.join(format!("code{index}.txt")))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let out = fs::read_to_string(dir.join(format!("out{index}.txt"))).unwrap();
    let first: serde_json::Value =
        serde_json::from_str(out.lines().next().unwrap_or("null")).unwrap_or_default();
    let reported = first["code"]
        .as_str()
        .or(first["event"].as_str())
        .unwrap_or("")
        .to_owned();
    (code, reported)
}

fn completed(measurement: &Measurement) -> usize {
    measurement
        .results
        .iter()
        .filter(|(code, _)| *code == 0)
        .count()
}

fn rejected_for_memory(measurement: &Measurement) -> usize {
    measurement
        .results
        .iter()
        .filter(|(code, reported)| *code == 1 && reported == "memory_limit_exceeded")
        .count()
}

#[test]
#[ignore = "systemd-run の MemoryMax が要る測定。release で動かす"]
fn 上限_1g_で_7mb_の文書を_8_本同時に動かしても_oom_kill_は_0_で_全部が完了する() {
    let dir = workspace("measure-8x7", 8, 7);
    let measurement = measure(&dir, 8, "1G");
    eprintln!(
        "8 本 x 7 MB（MemoryMax=1G）: oom_kill={} 完了={} 所要={:.1} 秒 結果={:?}",
        measurement.oom_kills,
        completed(&measurement),
        measurement.seconds,
        measurement.results
    );
    assert_eq!((measurement.oom_kills, completed(&measurement)), (0, 8));
}

#[test]
#[ignore = "systemd-run の MemoryMax が要る測定。release で動かす"]
fn 上限_1g_で_20mb_の文書は_kill_でなく_読む前に拒否される() {
    let dir = workspace("measure-20-reject", 1, 20);
    let measurement = measure(&dir, 1, "1G");
    eprintln!(
        "1 本 x 20 MB（MemoryMax=1G）: oom_kill={} 完了={} 拒否={} 所要={:.1} 秒 結果={:?}",
        measurement.oom_kills,
        completed(&measurement),
        rejected_for_memory(&measurement),
        measurement.seconds,
        measurement.results
    );
    assert_eq!(
        (measurement.oom_kills, rejected_for_memory(&measurement)),
        (0, 1)
    );
}

#[test]
#[ignore = "systemd-run の MemoryMax が要る測定。release で動かす"]
fn 上限_3g_なら_20mb_の文書は_予算に収まって完了する() {
    let dir = workspace("measure-20-fit", 1, 20);
    let measurement = measure(&dir, 1, "3G");
    eprintln!(
        "1 本 x 20 MB（MemoryMax=3G）: oom_kill={} 完了={} 所要={:.1} 秒 結果={:?}",
        measurement.oom_kills,
        completed(&measurement),
        measurement.seconds,
        measurement.results
    );
    assert_eq!((measurement.oom_kills, completed(&measurement)), (0, 1));
}
