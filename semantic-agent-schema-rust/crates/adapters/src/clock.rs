//! 現在時刻（Clock ポートの実装）。現在時刻を読んでよいのは adapters だけである。

use std::time::{SystemTime, UNIX_EPOCH};

use semantic_agent_schema_application::ports::Clock;
use semantic_agent_schema_domain::Timestamp;

/// OS の時計。UNIX 時刻の秒を返す（domain の Timestamp は秒）。時計が 1970 年より前なら 0。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let milliseconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            });
        Timestamp(milliseconds)
    }
}
