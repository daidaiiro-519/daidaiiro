//! 記録に書く・読む値。不変条件を持たない受動的なデータなので、フィールドは公開する。

use crate::aggregates::operation::operation::{OperationId, OperationKind};
use crate::aggregates::operation::violation::Violation;
use crate::values::change::Change;
use crate::values::concrete::RulePair;
use crate::values::hash::ContentHash;
use crate::values::judgment::Judgment;
use crate::values::path::Path;

/// 時刻。UNIX 時刻の秒。現在時刻は呼び出し側が渡す（domain は現在時刻を読まない）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub i64);

/// 書く操作の意図。文書を書く前に、記録へ先に書く。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteIntent {
    pub id: OperationId,
    pub kind: OperationKind,
    pub path: Path,
    /// 文書が従うスキーマの `$id`。
    pub schema_id: String,
    /// 文書が従う Concrete のハッシュ。
    pub concrete_hash: ContentHash,
    /// 書こうとする内容のハッシュ。
    pub content_hash: ContentHash,
    /// 位置ごとの変更の1件。理由を持つ。作成は、ルートを含むすべての位置の add。
    pub changes: Vec<Change>,
}

/// 確定のない意図。意図の行だけが在り、確定の行が無い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnconfirmedIntent {
    pub id: OperationId,
    pub kind: OperationKind,
    pub path: Path,
    pub content_hash: ContentHash,
    pub at: Timestamp,
}

/// 記録から読んだ操作。判定は複製でなく参照で持ち、読むときに引く。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    pub id: OperationId,
    pub kind: OperationKind,
    pub path: Path,
    /// 文書が従うスキーマの `$id`。
    pub schema_id: String,
    /// 操作の時点で文書が従った Concrete のハッシュ。
    pub concrete_hash: ContentHash,
    pub document_hash: ContentHash,
    pub at: Timestamp,
    /// 意図の行があれば、その内容のハッシュ。
    pub intent_hash: Option<ContentHash>,
    /// 確定の行があれば、その時刻。
    pub confirmed_at: Option<Timestamp>,
    pub changes: Vec<Change>,
    /// 機械的な検証の結果。検証を追記していなければ空。
    pub violations: Vec<Violation>,
    /// 参照した判定。参照した順。
    pub judgments: Vec<Judgment>,
    /// 判定を受け取っていない変更点の組。検証でなければ空。
    pub unjudged: Vec<RulePair>,
}

/// 変更点を求める基準。直前の意味的な検証（judge）の操作と、その操作が残した内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedBaseline {
    pub operation: OperationRecord,
    /// 判定した時点の内容（記録の contents からハッシュで引いたもの）。
    pub content: Vec<u8>,
}
