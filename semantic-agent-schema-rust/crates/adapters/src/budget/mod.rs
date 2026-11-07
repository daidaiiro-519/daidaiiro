//! メモリの予約。文書を読む前に、必要なメモリを見積もって予約を取り、取れなければ読まずに断る。
//!
//! 流れは3つ。①文書のバイト数から必要量を見積もる（`estimate`）。②空きメモリの一定割合を予算にし、
//! 他のプロセスの予約の合計と比べる（`decide`）。③予約をファイルのロックで持つ（`reservations`）。
//! 予算に空きが無ければ間隔をあけて待ち、待つ上限を超えたら断る。1つで予算全体を超える文書は、待たずに断る。
//! 予約はプロセスが持つファイルのロックなので、プロセスが kill されても OS が外す。

pub mod memory;
mod reservations;

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use semantic_agent_schema_domain::{ErrorCode, Failure};

pub use memory::{Snapshot, SystemMemory};
pub use reservations::Reservation;
use reservations::Reservations;

/// メモリの源。空きメモリと上限を返す。取れなければ `None`（その OS では予算を比べられない）。
pub trait MemorySource {
    fn snapshot(&self) -> Option<Snapshot>;
}

/// 文書1バイトあたりの最大メモリ（バイト）。
///
/// 出どころ：`validate` を実行ファイル（release）で動かし、`/usr/bin/time -f %M` で測った最大の常駐メモリ。
/// 項目が小さく多い文書（`{"id": n, "label": "item n", "note": "n"}` の並び）が最悪で、
/// 6.6 MB で 643 MB（97 倍）、2.8 MB で 267 MB（95 倍）、16.9 MB で 1.55 GB（92 倍）。
/// 項目が大きい文書（note が 400 字）は 7 MB で 85 MB（12 倍）。最悪の 97 倍に余裕を足して 100 倍にする。
pub const BYTES_PER_DOCUMENT_BYTE: u64 = 100;

/// 文書の大きさによらない固定の分（バイト）。空に近い文書の `validate` が使う最大メモリは 13.5 MB だった。
pub const FIXED_BYTES: u64 = 16 * 1024 * 1024;

/// 予算にする割合（パーセント）。空きメモリの 8 割までを予約に使い、残り 2 割は、見積もりの誤差と、
/// 予約を通さない他のプログラム（コーディングエージェントなど）の増加に当てる。
pub const BUDGET_PERCENT: u64 = 80;

/// 予算が空くのを待つ上限。7 MB の文書（検証に約 4 秒）が 8 本同時に来ても、7 番目が約 30 秒で通る。
/// 上限は、その 4 倍の余裕を取った 2 分にする。
pub const DEFAULT_MAX_WAIT: Duration = Duration::from_secs(120);

/// 再試行の間隔。検証の所要時間（秒単位）に対して十分に細かく、ロックの確認は軽い。
pub const DEFAULT_RETRY_INTERVAL: Duration = Duration::from_millis(200);

/// 文書のバイト数から、必要なメモリ（バイト）を見積もる。
pub fn estimate(document_bytes: u64) -> u64 {
    document_bytes
        .saturating_mul(BYTES_PER_DOCUMENT_BYTE)
        .saturating_add(FIXED_BYTES)
}

/// 予約を取ってよいかの判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 取ってよい。
    Granted,
    /// 他の予約が空くまで待つ。
    Wait,
    /// 1つで予算全体を超える。待っても取れない。
    TooLarge,
}

/// `need` を予約してよいか決める。`reserved` は他のプロセスが持つ予約の合計（`need` を含まない）。
///
/// 予算全体は `ceiling`（上限）の `BUDGET_PERCENT`。いま使える分は、空き（`available`）に、予約が使っている分
/// （`reserved`）を足し戻して、上限で切った値の `BUDGET_PERCENT`。足し戻すのは、予約したプロセスが使い始めた
/// メモリは空きから既に引かれていて、そのまま `reserved` を引くと二重に数えるため。
pub fn decide(need: u64, snapshot: Snapshot, reserved: u64) -> Decision {
    let share = |bytes: u64| bytes / 100 * BUDGET_PERCENT + bytes % 100 * BUDGET_PERCENT / 100;
    let whole = share(snapshot.ceiling);
    let usable = share(
        snapshot
            .available
            .saturating_add(reserved)
            .min(snapshot.ceiling),
    );
    if need > whole {
        Decision::TooLarge
    } else if reserved.saturating_add(need) > usable {
        Decision::Wait
    } else {
        Decision::Granted
    }
}

/// 予約を取る道具。メモリの源と、予約を置く場所と、待ち方を持つ。
#[derive(Debug)]
pub struct Budget<M> {
    memory: M,
    reservations: Reservations,
    max_wait: Duration,
    retry_interval: Duration,
}

impl Budget<SystemMemory> {
    /// 実物の OS のメモリと、一時ディレクトリ（全プロセスが共有する場所）の予約を使う。
    pub fn system() -> Self {
        let directory = std::env::temp_dir().join("semantic-agent-schema-memory");
        Self::new(
            SystemMemory,
            directory,
            DEFAULT_MAX_WAIT,
            DEFAULT_RETRY_INTERVAL,
        )
    }
}

impl<M: MemorySource> Budget<M> {
    pub fn new(
        memory: M,
        directory: PathBuf,
        max_wait: Duration,
        retry_interval: Duration,
    ) -> Self {
        Self {
            memory,
            reservations: Reservations::new(directory),
            max_wait,
            retry_interval,
        }
    }

    /// 生きている予約の合計（バイト）。持ち主が死んだ予約は、数えずに掃除する。
    pub fn reserved_total(&self) -> Result<u64, Failure> {
        self.reservations.total()
    }

    /// `need` バイトを予約する。予算が空くまで待ち、待つ上限を超えたら断る。
    /// 予約は、戻した値を落とすまで持つ。
    pub fn reserve(&self, need: u64) -> Result<Reservation, Failure> {
        let started = Instant::now();
        loop {
            let attempt = self.reservations.try_reserve(need, |reserved| {
                self.memory
                    .snapshot()
                    .map_or(Decision::Granted, |snapshot| {
                        decide(need, snapshot, reserved)
                    })
            })?;
            match attempt {
                Attempt::Granted(reservation) => return Ok(reservation),
                Attempt::TooLarge => return Err(too_large(need, self.memory.snapshot())),
                Attempt::Wait => {}
            }
            if started.elapsed() >= self.max_wait {
                return Err(timed_out(need, self.max_wait));
            }
            thread::sleep(self.retry_interval);
        }
    }
}

/// 予約を取る1回の試行の結果。
pub enum Attempt {
    Granted(Reservation),
    Wait,
    TooLarge,
}

fn megabytes(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

fn too_large(need: u64, snapshot: Option<Snapshot>) -> Failure {
    let whole = snapshot.map_or(0, |snapshot| snapshot.ceiling / 100 * BUDGET_PERCENT);
    Failure::new(
        ErrorCode::MemoryLimitExceeded,
        "",
        format!(
            "文書を読むのに約 {} MB 要るが、使えるメモリの予算は {} MB で収まらない",
            megabytes(need),
            megabytes(whole)
        ),
        "範囲を絞るか、ドキュメントを小さく分けるか、メモリに余裕のある環境で、同じコマンドをもう一度実行する",
    )
}

fn timed_out(need: u64, waited: Duration) -> Failure {
    Failure::new(
        ErrorCode::MemoryLimitExceeded,
        "",
        format!(
            "文書を読むのに約 {} MB 要るが、他のコマンドが使っていて {} 秒待っても空かなかった",
            megabytes(need),
            waited.as_secs()
        ),
        "他のコマンドが終わってから、同じコマンドをもう一度実行する",
    )
}
