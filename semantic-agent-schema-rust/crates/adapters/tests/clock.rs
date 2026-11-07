//! SystemClock の試験。時刻は単調でなくてよい。ミリ秒の UNIX 時刻として妥当なことだけを確かめる。

use semantic_agent_schema_adapters::clock::SystemClock;
use semantic_agent_schema_application::ports::Clock;

/// 2020-01-01 のミリ秒の UNIX 時刻。秒で返していれば、これを下回る。
const FROM_2020_MILLISECONDS: i64 = 1_577_836_800_000;

#[test]
fn 現在時刻は_0_より大きい() {
    assert!(SystemClock.now().0 > 0);
}

#[test]
fn 現在時刻はミリ秒の_unix_時刻である() {
    assert!(SystemClock.now().0 > FROM_2020_MILLISECONDS);
}
