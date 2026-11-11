use semantic_agent_schema_domain::Failure;

/// 書く操作（create ・ update）の間だけ取るロック。取るとガードを返し、ガードを落とすと放す。
/// 守るのは、Semantic Agent Schema の書き手どうしである。外のエディターの変更は、書く直前のハッシュの確かめで狭める。
/// 読むだけのコマンドと validate ・ judge は取らない。
pub trait WriteLock {
    /// ロックを持つ間だけ生きるガード。落とすと放す。
    type Guard;

    /// ロックを取る。ほかの書き手が持っていれば、放されるまで待つ。取れなければ失敗する。
    fn acquire(&self) -> Result<Self::Guard, Failure>;
}
