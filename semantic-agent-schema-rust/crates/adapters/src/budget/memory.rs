//! OS ごとの空きメモリの取得。
//!
//! Linux は `/proc/meminfo` の `MemAvailable` と、このプロセスの cgroup（v2）の上限と使用量の小さい方。
//! macOS は `sysctl -n hw.memsize` と `vm_stat`、Windows は `GlobalMemoryStatusEx`。

use super::MemorySource;

/// ある時点のメモリ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    /// いま新しく使えるメモリ（バイト）。
    pub available: u64,
    /// 使えるメモリの上限（バイト）。物理メモリか cgroup の上限の小さい方。
    pub ceiling: u64,
}

/// 実物の OS のメモリ。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMemory;

impl MemorySource for SystemMemory {
    fn snapshot(&self) -> Option<Snapshot> {
        system_snapshot()
    }
}

/// `/proc/meminfo` から `(MemAvailable, MemTotal)` をバイトで返す。
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        text.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kilobytes: u64 = rest.trim().strip_suffix("kB")?.trim().parse().ok()?;
            Some(kilobytes.saturating_mul(1024))
        })
    };
    Some((field("MemAvailable")?, field("MemTotal")?))
}

/// `/proc/self/cgroup` から cgroup v2 の path（`0::/…`）を返す。v1 だけなら `None`。
pub fn cgroup_v2_path(text: &str) -> Option<&str> {
    text.lines().find_map(|line| line.strip_prefix("0::"))
}

/// `memory.max` の値。`max`（上限なし）か読めない値は `None`。
pub fn parse_limit(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// `memory.stat` の `inactive_file`（回収できるページキャッシュ）。無ければ 0。
pub fn parse_inactive_file(text: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix("inactive_file ")?.trim().parse().ok())
        .unwrap_or(0)
}

/// cgroup 1階層の空き。`limit` までの余裕（使用量から回収できるキャッシュを除く）。
pub fn headroom(limit: u64, current: u64, inactive_file: u64) -> u64 {
    limit.saturating_sub(current.saturating_sub(inactive_file))
}

#[cfg(target_os = "linux")]
fn system_snapshot() -> Option<Snapshot> {
    use std::fs;
    use std::path::Path;

    let (available, total) = parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)?;
    let mut snapshot = Snapshot {
        available,
        ceiling: total,
    };
    let root = Path::new("/sys/fs/cgroup");
    let own = fs::read_to_string("/proc/self/cgroup").ok()?;
    let relative = cgroup_v2_path(&own).unwrap_or("/").trim_start_matches('/');
    // このプロセスの cgroup から根まで、上限のある階層をすべて見て、いちばん厳しい値を採る。
    let mut directory = root.join(relative);
    while directory.starts_with(root) {
        let limit = fs::read_to_string(directory.join("memory.max"))
            .ok()
            .and_then(|text| parse_limit(&text));
        let current = fs::read_to_string(directory.join("memory.current"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok());
        if let (Some(limit), Some(current)) = (limit, current) {
            let inactive = fs::read_to_string(directory.join("memory.stat"))
                .map_or(0, |text| parse_inactive_file(&text));
            snapshot.available = snapshot.available.min(headroom(limit, current, inactive));
            snapshot.ceiling = snapshot.ceiling.min(limit);
        }
        if !directory.pop() {
            break;
        }
    }
    Some(snapshot)
}

/// `vm_stat` の出力から、新しく使えるページの数（free + inactive + speculative）とページの大きさを返す。
pub fn parse_vm_stat(text: &str) -> Option<u64> {
    let page_size: u64 = text
        .lines()
        .next()?
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |name: &str| -> u64 {
        text.lines()
            .find_map(|line| {
                let rest = line.strip_prefix(name)?.trim_start_matches(':');
                rest.trim().trim_end_matches('.').parse().ok()
            })
            .unwrap_or(0)
    };
    let usable = pages("Pages free") + pages("Pages inactive") + pages("Pages speculative");
    Some(usable.saturating_mul(page_size))
}

#[cfg(target_os = "macos")]
fn system_snapshot() -> Option<Snapshot> {
    use std::process::Command;

    let run = |program: &str, args: &[&str]| {
        let output = Command::new(program).args(args).output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let total: u64 = run("sysctl", &["-n", "hw.memsize"])?.trim().parse().ok()?;
    let available = parse_vm_stat(&run("vm_stat", &[])?)?;
    Some(Snapshot {
        available: available.min(total),
        ceiling: total,
    })
}

#[cfg(windows)]
fn system_snapshot() -> Option<Snapshot> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    // SAFETY: MEMORYSTATUSEX は数値だけの構造体で、全部 0 が有効な値。dwLength を設定してから渡すのが API の決まり。
    let status = unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = u32::try_from(std::mem::size_of::<MEMORYSTATUSEX>()).ok()?;
        (GlobalMemoryStatusEx(&mut status) != 0).then_some(status)?
    };
    Some(Snapshot {
        available: status.ullAvailPhys,
        ceiling: status.ullTotalPhys,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn system_snapshot() -> Option<Snapshot> {
    None
}
