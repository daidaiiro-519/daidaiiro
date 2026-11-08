use semantic_agent_schema_domain::Timestamp;

/// 現在時刻。domain と application は現在時刻を読まないので、ここから受け取る。
pub trait Clock {
    fn now(&self) -> Timestamp;
}
