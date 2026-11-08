//! プロセスをまたぐ予約。予約ごとに `<バイト数>-<プロセス番号>-<通し番号>.reserve` のファイルを置き、
//! 予約するプロセスがそのファイルの排他ロックを持つ。ロックはプロセスが死ねば OS が外すので、
//! ロックが取れるファイルは持ち主が死んだ予約として、数えずに消す。
//! 予約の合計の計算と新しい予約の作成は、`gate.lock` の排他ロックの中で1つずつ行う。
//! バイト数をファイル名に置くのは、Windows ではロック中のファイルを他のハンドルから読めないため。

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use semantic_agent_schema_domain::{ErrorCode, Failure};

use super::{Attempt, Decision};

const GATE: &str = "gate.lock";
const SUFFIX: &str = ".reserve";

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// 取った予約。落とすとファイルを消す（消せなくても、ロックが外れるので数えられない）。
#[derive(Debug)]
pub struct Reservation {
    path: PathBuf,
    _lock: File,
    bytes: u64,
}

impl Reservation {
    /// 予約したバイト数。
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Debug)]
pub struct Reservations {
    directory: PathBuf,
}

impl Reservations {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    /// 生きている予約の合計。
    pub fn total(&self) -> Result<u64, Failure> {
        let _gate = self.gate()?;
        self.sweep().map_err(|error| unavailable(&error))
    }

    /// 合計を数え、`decide` が `Granted` を返せば予約のファイルを作ってロックを持つ。
    pub fn try_reserve(
        &self,
        need: u64,
        decide: impl FnOnce(u64) -> Decision,
    ) -> Result<Attempt, Failure> {
        let _gate = self.gate()?;
        let reserved = self.sweep().map_err(|error| unavailable(&error))?;
        Ok(match decide(reserved) {
            Decision::Wait => Attempt::Wait,
            Decision::TooLarge => Attempt::TooLarge,
            Decision::Granted => {
                Attempt::Granted(self.create(need).map_err(|error| unavailable(&error))?)
            }
        })
    }

    /// 全プロセスで1つずつにするためのロック。戻した値を落とすと外れる。
    fn gate(&self) -> Result<File, Failure> {
        fs::create_dir_all(&self.directory).map_err(|error| unavailable(&error))?;
        make_shared(&self.directory);
        let gate = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.directory.join(GATE))
            .map_err(|error| unavailable(&error))?;
        gate.lock().map_err(|error| unavailable(&error))?;
        Ok(gate)
    }

    /// 持ち主が死んだ予約を消し、生きている予約のバイト数を足す。
    fn sweep(&self) -> io::Result<u64> {
        let mut total: u64 = 0;
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(bytes) = parse_name(&name) else {
                continue;
            };
            let Ok(file) = File::open(entry.path()) else {
                continue;
            };
            match file.try_lock() {
                // 取れた＝持ち主が死んでいる。ロックを外してから消す（Windows はロック中に消せない）。
                Ok(()) => {
                    drop(file);
                    let _ = fs::remove_file(entry.path());
                }
                Err(TryLockError::WouldBlock | TryLockError::Error(_)) => {
                    total = total.saturating_add(bytes);
                }
            }
        }
        Ok(total)
    }

    fn create(&self, bytes: u64) -> io::Result<Reservation> {
        let number = SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let path = self
            .directory
            .join(format!("{bytes}-{}-{number}{SUFFIX}", std::process::id()));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        file.lock()?;
        Ok(Reservation {
            path,
            _lock: file,
            bytes,
        })
    }
}

/// `<バイト数>-….reserve` の名前からバイト数を取り出す。
fn parse_name(name: &str) -> Option<u64> {
    let stem = name.strip_suffix(SUFFIX)?;
    stem.split('-').next()?.parse().ok()
}

/// 他のユーザーのプロセスも予約を置けるように、ディレクトリを誰でも書ける（sticky bit つき）にする。
#[cfg(unix)]
fn make_shared(directory: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(directory, fs::Permissions::from_mode(0o1777));
}

#[cfg(not(unix))]
fn make_shared(_directory: &std::path::Path) {}

fn unavailable(error: &io::Error) -> Failure {
    Failure::new(
        ErrorCode::FileUnwritable,
        "",
        format!("メモリの予約を置く場所を使えない（{error}）"),
        "一時ディレクトリの書き込み権限と空き容量を確かめて、同じコマンドをもう一度実行する",
    )
}
