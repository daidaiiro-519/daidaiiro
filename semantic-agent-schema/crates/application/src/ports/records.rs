use semantic_agent_schema_domain::{
    Failure, Judgment, JudgmentTarget, OperationId, OperationRecord, Path, Timestamp,
    UnconfirmedIntent, Validation, WriteIntent,
};

/// 操作の記録。追記だけで、既存の行を書き換えも消しもしない。
/// 書く操作は `&mut self` で、読む操作は `&self` で受ける。時刻は呼び出し側が渡す。
pub trait Records {
    /// 操作の通し番号を 1 つ払い出す。1 から始まり、払い出すたびに増える。
    /// 同じ記録を別の接続やコマンドが使っていても、同じ番号を 2 度払い出さない。
    /// 払い出した番号を使わなくても、その番号は戻らない。
    fn next_sequence(&mut self) -> Result<u64, Failure>;

    /// 書く操作の意図を書く。文書を書く前に呼ぶ。同じ操作の id が在れば失敗する。
    fn write_intent(&mut self, intent: &WriteIntent, at: Timestamp) -> Result<(), Failure>;

    /// 意図に対する確定を書く。意図が無い操作の id なら `operation_not_found`。
    fn write_confirmation(&mut self, id: &OperationId, at: Timestamp) -> Result<(), Failure>;

    /// 検証と、今回新しく受け取った判定を、1つのトランザクションで追記する。
    /// `judgments` は今回新しく受け取った判定だけで、それだけを判定の行として足す。`model` はそれを判定したモデルの名前。
    /// 検証が参照する判定のうち `judgments` に無いものは、記録に既に在る判定でなければならない。
    /// 無ければ `response_mismatch` で、何も書かない。参照の表には、新しい判定と既存の判定の両方を書く。
    fn append_validation(
        &mut self,
        validation: &Validation,
        judgments: &[Judgment],
        model: &str,
        at: Timestamp,
    ) -> Result<(), Failure>;

    /// 判定を対象で引く。同じ対象の判定が複数あれば、後に追記したものを返す。
    fn find_judgment(&self, target: &JudgmentTarget) -> Result<Option<Judgment>, Failure>;

    /// 判定を対象で、まとめて引く。見つかった判定を、`targets` の何番目の対象のものかといっしょに返す
    /// （判定が無い対象は返さない。並びは番号の昇順）。`find_judgment` を 1 件ずつ呼んだ結果と同じになる。
    /// 組が多いときに、実装が個別の問い合わせを避けられるようにある。
    fn find_judgments(
        &self,
        targets: &[&JudgmentTarget],
    ) -> Result<Vec<(usize, Judgment)>, Failure> {
        let mut found = Vec::new();
        for (index, target) in targets.iter().enumerate() {
            if let Some(judgment) = self.find_judgment(target)? {
                found.push((index, judgment));
            }
        }
        Ok(found)
    }

    /// 操作を id で引く。無ければ `operation_not_found`。
    fn find_operation(&self, id: &OperationId) -> Result<OperationRecord, Failure>;

    /// 操作を新しい順に返す。`paths` が空ならすべての path、空でなければその path の操作だけ。
    /// `limit` が `None` なら件数を絞らない。
    fn list_operations(
        &self,
        paths: &[Path],
        limit: Option<usize>,
    ) -> Result<Vec<OperationRecord>, Failure>;

    /// 確定のない意図の一覧を、書いた順に返す。
    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure>;
}
