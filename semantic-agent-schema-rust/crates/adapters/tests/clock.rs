//! SystemClock の試験。時刻は単調でなくてよい。秒の UNIX 時刻として妥当（domain の Timestamp は秒）なことだけを確かめる。

use semantic_agent_schema_adapters::outbound::clock::SystemClock;
use semantic_agent_schema_application::ports::Clock;

/// 2020-01-01 の秒の UNIX 時刻。ミリ秒で返していれば、これの 1000 倍ほどになる。
const FROM_2020_SECONDS: i64 = 1_577_836_800;

#[test]
fn 現在時刻は_0_より大きい() {
    assert!(SystemClock.now().0 > 0);
}

#[test]
fn 現在時刻は秒の_unix_時刻である() {
    let now = SystemClock.now().0;
    assert!(now > FROM_2020_SECONDS && now < FROM_2020_SECONDS * 10);
}
