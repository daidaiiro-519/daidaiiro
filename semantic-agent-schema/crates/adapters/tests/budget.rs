//! メモリの予約（budget）の試験。予算の計算は代役のメモリの源で、予約はテストごとの一時ディレクトリで確かめる。
//! 別のプロセスから取る試験は、この試験の実行ファイル自身を子として起動する（`child_` で始まる `#[ignore]` の試験が子の本体）。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use semantic_agent_schema_adapters::budget::memory::{
    cgroup_v2_path, headroom, parse_inactive_file, parse_limit, parse_meminfo, parse_vm_stat,
};
use semantic_agent_schema_adapters::budget::{
    BYTES_PER_DOCUMENT_BYTE, Budget, Decision, FIXED_BYTES, MemorySource, Snapshot, decide,
    estimate,
};
use semantic_agent_schema_domain::ErrorCode;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// 試験ごとの一時ディレクトリ。落とすときに消す。
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("budget-{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn reservations(&self) -> PathBuf {
        self.0.join("reservations")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 代役のメモリの源。決まった値を返す。
struct Fixed(Option<Snapshot>);

impl MemorySource for Fixed {
    fn snapshot(&self) -> Option<Snapshot> {
        self.0
    }
}

/// 上限 1000、空き 1000 のメモリ。予算全体は 800。
const THOUSAND: Snapshot = Snapshot {
    available: 1000,
    ceiling: 1000,
};

fn budget(directory: &Path, wait_ms: u64) -> Budget<Fixed> {
    Budget::new(
        Fixed(Some(THOUSAND)),
        directory.to_path_buf(),
        Duration::from_millis(wait_ms),
        Duration::from_millis(10),
    )
}

// ---- 見積もり ----

#[test]
fn 見積もりは_バイト数かける係数に_固定分を足す() {
    assert_eq!(estimate(1000), 1000 * BYTES_PER_DOCUMENT_BYTE + FIXED_BYTES);
}

#[test]
fn 見積もりは_あふれずに_上限で止まる() {
    assert_eq!(estimate(u64::MAX), u64::MAX);
}

// ---- 予算の比較 ----

fn snapshot(available: u64, ceiling: u64) -> Snapshot {
    Snapshot { available, ceiling }
}

/// 期待と違う行の説明。
fn decision_mismatches(cases: &[(&str, u64, Snapshot, u64, Decision)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(name, need, snapshot, reserved, expected)| {
            let actual = decide(*need, *snapshot, *reserved);
            (actual != *expected).then(|| format!("{name}: {actual:?}"))
        })
        .collect()
}

#[test]
fn 予算の比較の表() {
    let cases = [
        (
            "予算に収まる",
            800,
            snapshot(1000, 1000),
            0,
            Decision::Granted,
        ),
        (
            "予算ちょうどは収まる",
            800,
            snapshot(1000, 1000),
            0,
            Decision::Granted,
        ),
        (
            "1つで予算全体を超えれば待たずに断る",
            801,
            snapshot(1000, 1000),
            0,
            Decision::TooLarge,
        ),
        (
            "他の予約があって収まらなければ待つ",
            300,
            snapshot(1000, 1000),
            600,
            Decision::Wait,
        ),
        (
            "他の予約と合わせて予算ちょうどなら取れる",
            200,
            snapshot(1000, 1000),
            600,
            Decision::Granted,
        ),
        (
            "空きが少なければ待つ",
            500,
            snapshot(400, 1000),
            0,
            Decision::Wait,
        ),
        (
            "予約が使い始めた分は足し戻す",
            100,
            snapshot(300, 1000),
            600,
            Decision::Granted,
        ),
        (
            "足し戻しても上限で切る",
            300,
            snapshot(900, 1000),
            600,
            Decision::Wait,
        ),
        (
            "上限は予算全体の判定だけに使う",
            801,
            snapshot(0, 1000),
            0,
            Decision::TooLarge,
        ),
    ];
    assert_eq!(decision_mismatches(&cases), Vec::<String>::new());
}

#[test]
fn 割合の計算は_大きな値でもあふれない() {
    assert_eq!(
        decide(1, snapshot(u64::MAX, u64::MAX), 0),
        Decision::Granted
    );
}

// ---- OS のメモリの読み取り ----

#[test]
fn meminfo_から_空きと全体を読む() {
    let text = "MemTotal:       16000000 kB\nMemFree: 1 kB\nMemAvailable:    8000000 kB\n";
    assert_eq!(
        parse_meminfo(text),
        Some((8_000_000 * 1024, 16_000_000 * 1024))
    );
}

#[test]
fn meminfo_に_空きが無ければ_none() {
    assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
}

#[test]
fn cgroup_v2_の_path_を読む() {
    assert_eq!(
        cgroup_v2_path("0::/user.slice/run-1.scope\n"),
        Some("/user.slice/run-1.scope")
    );
}

#[test]
fn cgroup_v1_だけなら_path_は_none() {
    assert_eq!(cgroup_v2_path("12:memory:/foo\n"), None);
}

#[test]
fn memory_max_の_max_は_上限なし() {
    assert_eq!(parse_limit("max\n"), None);
}

#[test]
fn memory_max_の数は_上限() {
    assert_eq!(parse_limit("1073741824\n"), Some(1_073_741_824));
}

#[test]
fn memory_stat_から_inactive_file_を読む() {
    assert_eq!(
        parse_inactive_file("anon 1\ninactive_file 4096\nfile 9\n"),
        4096
    );
}

#[test]
fn cgroup_の余裕は_使用量から回収できるキャッシュを除く() {
    assert_eq!(headroom(1000, 700, 200), 500);
}

#[test]
fn cgroup_の余裕は_負にならない() {
    assert_eq!(headroom(1000, 5000, 0), 0);
}

#[test]
fn vm_stat_から_使えるメモリを求める() {
    let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                               10.\nPages active:                             99.\nPages inactive:                           20.\nPages speculative:                         5.\n";
    assert_eq!(parse_vm_stat(text), Some(35 * 16384));
}

// ---- 予約の合計と掃除 ----

#[test]
fn 予約の合計は_持っている予約の和() {
    let temp = Temp::new("sum");
    let budget = budget(&temp.reservations(), 100);
    let _first = budget.reserve(100).unwrap();
    let _second = budget.reserve(250).unwrap();
    assert_eq!(budget.reserved_total().unwrap(), 350);
}

#[test]
fn 予約を落とすと_合計から外れる() {
    let temp = Temp::new("drop");
    let budget = budget(&temp.reservations(), 100);
    drop(budget.reserve(100).unwrap());
    assert_eq!(budget.reserved_total().unwrap(), 0);
}

fn reserve_files(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".reserve"))
        .collect();
    names.sort();
    names
}

#[test]
fn ロックされていない予約は_持ち主が死んだものとして数えない() {
    let temp = Temp::new("dead");
    fs::create_dir_all(temp.reservations()).unwrap();
    fs::write(temp.reservations().join("500-1-1.reserve"), "").unwrap();
    assert_eq!(
        budget(&temp.reservations(), 100).reserved_total().unwrap(),
        0
    );
}

#[test]
fn ロックされていない予約は_掃除で消える() {
    let temp = Temp::new("sweep");
    fs::create_dir_all(temp.reservations()).unwrap();
    fs::write(temp.reservations().join("500-1-1.reserve"), "").unwrap();
    budget(&temp.reservations(), 100).reserved_total().unwrap();
    assert_eq!(reserve_files(&temp.reservations()), Vec::<String>::new());
}

// ---- 拒否と待ち ----

#[test]
fn 予算全体を超える要求は_待たずに断る() {
    let temp = Temp::new("toolarge");
    let started = Instant::now();
    let error = budget(&temp.reservations(), 5000).reserve(801).unwrap_err();
    assert_eq!(
        (
            error.code(),
            started.elapsed() < Duration::from_millis(1000)
        ),
        (ErrorCode::MemoryLimitExceeded, true)
    );
}

#[test]
fn 断った要求は_予約を残さない() {
    let temp = Temp::new("rejected-clean");
    let budget = budget(&temp.reservations(), 100);
    budget.reserve(801).unwrap_err();
    assert_eq!(budget.reserved_total().unwrap(), 0);
}

#[test]
fn 空きが無ければ_待つ上限まで待って断る() {
    let temp = Temp::new("timeout");
    let budget = budget(&temp.reservations(), 150);
    let _held = budget.reserve(600).unwrap();
    let started = Instant::now();
    let error = budget.reserve(600).unwrap_err();
    assert_eq!(
        (
            error.code(),
            started.elapsed() >= Duration::from_millis(150)
        ),
        (ErrorCode::MemoryLimitExceeded, true)
    );
}

#[test]
fn 空きが出たら_待っていた要求が取れる() {
    let temp = Temp::new("wait-then-grant");
    let directory = temp.reservations();
    let budget = budget(&directory, 5000);
    let held = budget.reserve(600).unwrap();
    let releaser = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    let granted = budget.reserve(600);
    releaser.join().unwrap();
    assert_eq!(granted.unwrap().bytes(), 600);
}

#[test]
fn メモリの源が使えなければ_予算を比べずに取れる() {
    let temp = Temp::new("no-source");
    let budget = Budget::new(
        Fixed(None),
        temp.reservations(),
        Duration::from_millis(100),
        Duration::from_millis(10),
    );
    assert_eq!(budget.reserve(u64::MAX / 2).unwrap().bytes(), u64::MAX / 2);
}

// ---- 別のプロセス ----

const CHILD_DIRECTORY: &str = "BUDGET_TEST_DIRECTORY";
const CHILD_NEED: &str = "BUDGET_TEST_NEED";
const CHILD_HOLD_MS: &str = "BUDGET_TEST_HOLD_MS";

/// 子の本体。予約を取り、取れたら合計を1行で出し、決まった時間（0 なら死ぬまで）持つ。
#[test]
#[ignore = "別のプロセスから取る試験が、子として起動する"]
fn child_reserve_and_hold() {
    let directory = PathBuf::from(std::env::var(CHILD_DIRECTORY).unwrap());
    let need: u64 = std::env::var(CHILD_NEED).unwrap().parse().unwrap();
    let hold: u64 = std::env::var(CHILD_HOLD_MS).unwrap().parse().unwrap();
    let budget = budget(&directory, 60_000);
    let _reservation = budget.reserve(need).unwrap();
    println!("granted {}", budget.reserved_total().unwrap());
    thread::sleep(Duration::from_millis(if hold == 0 {
        600_000
    } else {
        hold
    }));
}

struct Held {
    child: Child,
    lines: BufReader<std::process::ChildStdout>,
}

impl Held {
    /// 子を起動する。
    fn start(directory: &Path, need: u64, hold_ms: u64) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "child_reserve_and_hold",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_DIRECTORY, directory)
            .env(CHILD_NEED, need.to_string())
            .env(CHILD_HOLD_MS, hold_ms.to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap());
        Self { child, lines }
    }

    /// 子が予約を取れたときの、合計を返す。試験の実行ファイルは行頭に `test … ... ` を出すので、`granted ` の後ろを読む。
    fn granted_total(&mut self) -> u64 {
        let mut line = String::new();
        while !line.contains("granted ") {
            line.clear();
            let read = self.lines.read_line(&mut line).unwrap();
            assert_ne!(read, 0, "子が予約を取らずに終わった");
        }
        let (_, total) = line.split_once("granted ").unwrap();
        total.trim().parse().unwrap()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn 別のプロセスの予約も_合計に入る() {
    let temp = Temp::new("other-process");
    let mut held = Held::start(&temp.reservations(), 300, 0);
    held.granted_total();
    assert_eq!(
        budget(&temp.reservations(), 100).reserved_total().unwrap(),
        300
    );
}

#[test]
fn 別のプロセスが予算を使っていれば_自分は待って断られる() {
    let temp = Temp::new("other-blocks");
    let mut held = Held::start(&temp.reservations(), 600, 0);
    held.granted_total();
    let error = budget(&temp.reservations(), 100).reserve(600).unwrap_err();
    assert_eq!(error.code(), ErrorCode::MemoryLimitExceeded);
}

#[test]
fn kill_したプロセスの予約は_残らない() {
    let temp = Temp::new("kill");
    let mut held = Held::start(&temp.reservations(), 600, 0);
    held.granted_total();
    held.child.kill().unwrap();
    held.child.wait().unwrap();
    assert_eq!(
        budget(&temp.reservations(), 100).reserved_total().unwrap(),
        0
    );
}

#[test]
fn kill_したプロセスの予約ファイルは_掃除で消える() {
    let temp = Temp::new("kill-sweep");
    let mut held = Held::start(&temp.reservations(), 600, 0);
    held.granted_total();
    held.child.kill().unwrap();
    held.child.wait().unwrap();
    budget(&temp.reservations(), 100).reserved_total().unwrap();
    assert_eq!(reserve_files(&temp.reservations()), Vec::<String>::new());
}

#[test]
fn kill_したあとは_同じ量をすぐ取れる() {
    let temp = Temp::new("kill-reuse");
    let mut held = Held::start(&temp.reservations(), 700, 0);
    held.granted_total();
    held.child.kill().unwrap();
    held.child.wait().unwrap();
    assert_eq!(
        budget(&temp.reservations(), 100)
            .reserve(700)
            .unwrap()
            .bytes(),
        700
    );
}

/// 子を `count` 本同時に起動し、それぞれが予約を取れた時点の合計の最大を返す。
fn largest_total_seen(directory: &Path, count: usize, need: u64, hold_ms: u64) -> u64 {
    let mut children: Vec<Held> = (0..count)
        .map(|_| Held::start(directory, need, hold_ms))
        .collect();
    children
        .iter_mut()
        .map(Held::granted_total)
        .max()
        .unwrap_or(0)
}

#[test]
fn 複数のプロセスから同時に取っても_予算を超えない() {
    let temp = Temp::new("concurrent");
    // 予算全体は 800。1本 300 の予約を 6 本同時に取ると、同時に持てるのは 2 本（合計 600）まで。
    let largest = largest_total_seen(&temp.reservations(), 6, 300, 400);
    assert!(
        largest <= 800,
        "同時に持つ予約が予算 800 を超えた: {largest}"
    );
}
