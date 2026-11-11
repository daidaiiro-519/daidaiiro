use semantic_agent_schema_domain::{
    ContentHash, Document, Failure, JudgedBaseline, Judgment, JudgmentTarget, Operation,
    OperationId, OperationRecord, Path, Pointer, Reason, Timestamp, UnconfirmedIntent, WriteIntent,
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
    /// `judgments` は今回新しく受け取った判定だけで、それだけを判定の行として足す。
    /// `document` は判定した時点の内容で、同じハッシュの内容が記録に無いときだけ足す。
    /// 検証が参照する判定のうち `judgments` に無いものは、記録に既に在る判定でなければならない。
    /// 無ければ `response_mismatch` で、何も書かない。参照の表には、新しい判定と既存の判定の両方を書く。
    fn append_operation(
        &mut self,
        operation: &Operation,
        judgments: &[Judgment],
        document: &Document,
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
    /// `locations` が空なら位置で絞らない。空でなければ、その位置の change を持つ操作だけ。
    /// `limit` が `None` なら件数を絞らない。
    fn list_operations(
        &self,
        paths: &[Path],
        locations: &[Pointer],
        limit: Option<usize>,
    ) -> Result<Vec<OperationRecord>, Failure>;

    /// `path` の `locations` ごとの、最新の判定を返す。位置に判定が無ければ、その位置は返さない。
    /// 同じ位置に rule や内容の違う判定が複数在るときも、最後に追記した 1 件だけを位置ごとに返す。
    fn latest_judgments(
        &self,
        path: &Path,
        locations: &[Pointer],
    ) -> Result<Vec<Judgment>, Failure>;

    /// `path` の `location` の、最後の change の理由。確定した操作の change だけを数える。無ければ `None`。
    fn last_change_reason(
        &self,
        path: &Path,
        location: &Pointer,
    ) -> Result<Option<Reason>, Failure>;

    /// `path` の内容を `hash` にした、最後の操作（作成か更新で、確定したもの）。無ければ `None`。
    fn operation_setting(
        &self,
        path: &Path,
        hash: &ContentHash,
    ) -> Result<Option<OperationRecord>, Failure>;

    /// `path` の直前の意味的な検証（judge）の操作と、その操作が残した内容（変更点の基準）。無ければ `None`。
    /// 機械的な検証（validate）は数えない。
    fn last_judged(&self, path: &Path) -> Result<Option<JudgedBaseline>, Failure>;

    /// Concrete のハッシュが `concrete` の操作が参照した判定を、重ねずに返す。
    fn judgments_of_concrete(&self, concrete: &ContentHash) -> Result<Vec<Judgment>, Failure>;

    /// 内容のハッシュ `hash` の、判定した時点の内容。記録に無ければ `None`。
    fn content_of(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, Failure>;

    /// 確定のない意図の一覧を、書いた順に返す。
    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure>;
}
