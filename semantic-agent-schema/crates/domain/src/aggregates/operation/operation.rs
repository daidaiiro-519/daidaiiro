use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::aggregates::document::document::Document;
use crate::aggregates::operation::violation::Violation;
use crate::failure::{ErrorCode, Failure};
use crate::services::coverage::{Coverage, require_coverage};
use crate::values::concrete::RulePair;
use crate::values::hash::ContentHash;
use crate::values::judgment::{Judgment, JudgmentId};
use crate::values::judgment_target::JudgmentTarget;
use crate::values::path::Path;

/// 操作の id。集約「操作」を識別する。空でない文字列。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationId(String);

impl OperationId {
    /// 空なら `arguments_invalid` の Failure を返す。
    pub fn new(value: &str) -> Result<Self, Failure> {
        if value.is_empty() {
            return Err(Failure::new(
                ErrorCode::ArgumentsInvalid,
                "",
                "操作の id が空である".to_owned(),
                "空でない操作の id を指定し直す",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 操作の種類。create ・ update は書く操作、validate は機械的な検証、judge は意味的な検証の判定の受け取り。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationKind {
    Create,
    Update,
    Validate,
    Judge,
}

impl OperationKind {
    pub const ALL: [OperationKind; 4] = [
        OperationKind::Create,
        OperationKind::Update,
        OperationKind::Validate,
        OperationKind::Judge,
    ];

    /// `as_str` の逆。どれでもなければ None。
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            OperationKind::Create => "create",
            OperationKind::Update => "update",
            OperationKind::Validate => "validate",
            OperationKind::Judge => "judge",
        }
    }
}

/// 集約「操作」。1 回の操作の記録で、追記だけの記録の 1 件になる。ID は操作の id、種類は create ・ update ・ validate ・ judge。
///
/// 持つのは、対象の path ・ Concrete の `$id` とハッシュ ・ 文書のハッシュ ・ 機械的な検証の結果（違反の一覧）・
/// 参照する判定の id の並び ・ 判定を受け取っていない変更点の組の並び。判定の複製も、文書の全文も持たない。
///
/// この型が守る不変条件は 3 つ。
/// - 参照する判定は、その操作の時点で、いまの評価から作った組と同じ対象のものである（作る関数が照合する）。
/// - 判定を受け取っていない変更点の組は、判定にせず、組の並びとして持つ。
/// - 網羅の件数（判定済み ・ 違反 ・ 未判定）は持たず、参照から導く（`coverage`）。
///
/// 作ったあとに変える関数は無い。「書き換えも削除もしない」は、保存の仕組みが守る。
/// 書く操作のロックとハッシュの照合は、application が書く経路の順で守る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    id: OperationId,
    kind: OperationKind,
    path: Path,
    schema_id: String,
    concrete_hash: ContentHash,
    document_hash: ContentHash,
    violations: Vec<Violation>,
    judgments: Vec<JudgmentId>,
    unjudged: Vec<RulePair>,
}

impl Operation {
    /// 操作を作る。`referenced` の判定の対象が、`current`（いまの評価から作った組と対象）のどれかと同じでなければ、
    /// `response_mismatch` の Failure を返す。同じ判定を複数回参照しても、参照は 1 つにする。
    /// 判定を受け取っていない変更点の組は、組の並びとして持つ。`requested` は判定の依頼に入れる組（変更点に当たる組）で、
    /// そのうち、参照する判定の対象に当たらないものが、判定を受け取っていない組になる。
    #[expect(
        clippy::too_many_arguments,
        reason = "操作の同一性（id ・ 種類 ・ 文書 ・ スキーマ ・ Concrete）と結果（違反 ・ 参照 ・ 組 ・ 判定の依頼に入れる組）を、作るときに全部そろえる"
    )]
    pub fn new(
        id: OperationId,
        kind: OperationKind,
        document: &Document,
        schema_id: &str,
        concrete_hash: ContentHash,
        violations: Vec<Violation>,
        referenced: &[Judgment],
        current: &[(RulePair, JudgmentTarget)],
        requested: &[RulePair],
    ) -> Result<Self, Failure> {
        let judgment_targets: HashSet<&JudgmentTarget> =
            current.iter().map(|(_, target)| target).collect();
        let foreign: Vec<String> = referenced
            .iter()
            .filter(|judgment| !judgment_targets.contains(judgment.target()))
            .map(|judgment| {
                format!(
                    "{}（位置 {}）",
                    judgment.id(),
                    judgment.target().instance_location()
                )
            })
            .collect();
        if !foreign.is_empty() {
            return Err(Failure::new(
                ErrorCode::ResponseMismatch,
                document.path().as_str(),
                format!("参照する判定の対象が、いまの評価から作った組の対象と違う：{foreign:?}"),
                "文書を読み直し、いまの評価から組を作り直して、その組の判定だけを参照する",
            ));
        }
        let mut seen: HashSet<JudgmentId> = HashSet::new();
        let judgments: Vec<JudgmentId> = referenced
            .iter()
            .map(Judgment::id)
            .filter(|id| seen.insert(id.clone()))
            .collect();
        let referenced_targets: HashSet<&JudgmentTarget> =
            referenced.iter().map(Judgment::target).collect();
        let requested: HashSet<&RulePair> = requested.iter().collect();
        let unjudged: Vec<RulePair> = current
            .iter()
            .filter(|(pair, target)| {
                requested.contains(pair) && !referenced_targets.contains(target)
            })
            .map(|(pair, _)| pair.clone())
            .collect();
        Ok(Self {
            id,
            kind,
            path: document.path().clone(),
            schema_id: schema_id.to_owned(),
            concrete_hash,
            document_hash: document.hash().clone(),
            violations,
            judgments,
            unjudged,
        })
    }

    pub fn id(&self) -> &OperationId {
        &self.id
    }

    pub fn kind(&self) -> OperationKind {
        self.kind
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 文書が従うスキーマの `$id`。
    pub fn schema_id(&self) -> &str {
        &self.schema_id
    }

    /// 操作の時点で、文書が従った Concrete のハッシュ。
    pub fn concrete_hash(&self) -> &ContentHash {
        &self.concrete_hash
    }

    /// 判定を受け取っていない変更点の組。判定の rule と位置の並びで、いまの評価の順。
    pub fn unjudged_pairs(&self) -> &[RulePair] {
        &self.unjudged
    }

    /// 操作の時点の文書のハッシュ。
    pub fn document_hash(&self) -> &ContentHash {
        &self.document_hash
    }

    /// 機械的な検証の結果。
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// 参照する判定の id。
    pub fn judgments(&self) -> &[JudgmentId] {
        &self.judgments
    }

    /// 網羅の状況を、参照とその時点の組（`current`）から導く。`resolve` は判定の id から判定を引く。
    /// 引けない参照は、その判定が無いものとして数える。
    pub fn coverage<'a>(
        &self,
        current: &[(RulePair, JudgmentTarget)],
        resolve: impl Fn(&JudgmentId) -> Option<&'a Judgment>,
    ) -> Coverage {
        let by_target: HashMap<&JudgmentTarget, &Judgment> = self
            .judgments
            .iter()
            .filter_map(&resolve)
            .map(|judgment| (judgment.target(), judgment))
            .collect();
        require_coverage(current, |target| by_target.get(target).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::judgment::{JudgedBy, Verdict};
    use crate::values::pointer::Pointer;

    fn entry(rule: &str, value: &[u8]) -> (RulePair, JudgmentTarget) {
        let location = Pointer::new("/p").unwrap();
        let target = JudgmentTarget::new(
            ContentHash::of(rule.as_bytes()),
            rule,
            Path::new("a.json").unwrap(),
            location.clone(),
            ContentHash::of(value),
        );
        (RulePair::new(rule.to_owned(), location), target)
    }

    fn judgment(entry: &(RulePair, JudgmentTarget), verdict: Verdict) -> Judgment {
        Judgment::new(entry.1.clone(), verdict, JudgedBy::Ai, "r").unwrap()
    }

    fn document() -> Document {
        Document::new(Path::new("a.json").unwrap(), b"{}".to_vec())
    }

    fn operation_id() -> OperationId {
        OperationId::new("op-1").unwrap()
    }

    fn operation(
        referenced: &[Judgment],
        current: &[(RulePair, JudgmentTarget)],
    ) -> Result<Operation, Failure> {
        let requested: Vec<RulePair> = current.iter().map(|(pair, _)| pair.clone()).collect();
        operation_requesting(referenced, current, &requested)
    }

    fn operation_requesting(
        referenced: &[Judgment],
        current: &[(RulePair, JudgmentTarget)],
        requested: &[RulePair],
    ) -> Result<Operation, Failure> {
        Operation::new(
            operation_id(),
            OperationKind::Judge,
            &document(),
            "urn:test:c:v1",
            ContentHash::of(b"concrete"),
            vec![],
            referenced,
            current,
            requested,
        )
    }

    #[test]
    fn 操作の_id_は空を拒否する() {
        assert_eq!(
            OperationId::new("").unwrap_err().code(),
            ErrorCode::ArgumentsInvalid
        );
        assert_eq!(operation_id().as_str(), "op-1");
    }

    #[test]
    fn 操作の種類は_文字列から戻せ_知らない文字列は_none() {
        let kinds: Vec<Option<OperationKind>> = OperationKind::ALL
            .into_iter()
            .map(|kind| OperationKind::parse(kind.as_str()))
            .collect();
        assert_eq!(kinds, OperationKind::ALL.map(Some));
        assert_eq!(OperationKind::parse("x"), None);
    }

    #[test]
    fn 作ると_持つものを取り出せる() {
        let current = [entry("a", b"1")];
        let judgments = [judgment(&current[0], Verdict::Verified)];
        let made = operation(&judgments, &current).unwrap();
        assert_eq!(made.id(), &operation_id());
        assert_eq!(made.kind(), OperationKind::Judge);
        assert_eq!(made.path().as_str(), "a.json");
        assert_eq!(made.document_hash(), document().hash());
        assert_eq!(made.violations(), []);
        assert_eq!(made.judgments(), [judgments[0].id()]);
        assert_eq!(made.concrete_hash(), &ContentHash::of(b"concrete"));
    }

    #[test]
    fn 判定を受け取っていない組を_組の並びとして持つ() {
        let current = [entry("a", b"1"), entry("b", b"1"), entry("c", b"1")];
        let judgments = [judgment(&current[1], Verdict::Verified)];
        let made = operation(&judgments, &current).unwrap();
        let rules: Vec<&str> = made
            .unjudged_pairs()
            .iter()
            .map(RulePair::rule_id)
            .collect();
        assert_eq!(rules, ["a", "c"]);
    }

    #[test]
    fn 判定の依頼に入れなかった組は_判定が無くても_受け取っていない組に数えない() {
        let current = [entry("a", b"1"), entry("b", b"1")];
        let made =
            operation_requesting(&[], &current, std::slice::from_ref(&current[1].0)).unwrap();
        let rules: Vec<&str> = made
            .unjudged_pairs()
            .iter()
            .map(RulePair::rule_id)
            .collect();
        assert_eq!(rules, ["b"]);
    }

    #[test]
    fn 対象が組と違う判定の参照は拒否する() {
        let current = [entry("a", b"1")];
        let stale = judgment(&entry("a", b"2"), Verdict::Verified);
        let failure = operation(&[stale], &current).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ResponseMismatch);
        assert_eq!(failure.path(), "a.json");
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn 組の一部と同じ対象の判定は_一部でも違うものがあれば拒否する() {
        let current = [entry("a", b"1"), entry("b", b"1")];
        let good = judgment(&current[0], Verdict::Verified);
        let foreign = judgment(&entry("c", b"1"), Verdict::Verified);
        assert!(operation(&[good, foreign], &current).is_err());
    }

    #[test]
    fn 同じ判定を重ねて参照しても_参照は_1_つ() {
        let current = [entry("a", b"1")];
        let one = judgment(&current[0], Verdict::Verified);
        let made = operation(&[one.clone(), one.clone()], &current).unwrap();
        assert_eq!(made.judgments(), [one.id()]);
    }

    #[test]
    fn 件数は持たず_参照とその時点の組から導く() {
        let current = [entry("a", b"1"), entry("b", b"1"), entry("c", b"1")];
        let judgments = [
            judgment(&current[0], Verdict::Verified),
            judgment(&current[1], Verdict::Violated),
        ];
        let made = operation(&judgments, &current).unwrap();
        let store: HashMap<JudgmentId, Judgment> =
            judgments.iter().map(|j| (j.id(), j.clone())).collect();
        let now = made.coverage(&current, |id| store.get(id));
        assert_eq!(
            (
                now.judged_count(),
                now.violated_count(),
                now.unjudged_count()
            ),
            (2, 1, 1)
        );
        // 文書が変わって c の対象が変わっても、参照は同じまま、その時点の組から導き直す。
        let later = [
            entry("a", b"1"),
            entry("b", b"1"),
            entry("c", b"2"),
            entry("d", b"1"),
        ];
        let then = made.coverage(&later, |id| store.get(id));
        assert_eq!(
            (
                then.judged_count(),
                then.violated_count(),
                then.unjudged_count()
            ),
            (2, 1, 2)
        );
    }

    #[test]
    fn 引けない参照は_判定が無いものとして数える() {
        let current = [entry("a", b"1")];
        let judgments = [judgment(&current[0], Verdict::Verified)];
        let made = operation(&judgments, &current).unwrap();
        let now = made.coverage(&current, |_| None);
        assert_eq!((now.judged_count(), now.unjudged_count()), (0, 1));
    }
}
