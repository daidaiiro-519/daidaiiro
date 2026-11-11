//! 変更の確認（review）のまとめ。変わった位置ごとに、記録の change と判定を結び付ける。
//! 記録を読むのは呼び出し側で、ここは渡された値だけで決める（ポートを呼ばない）。

use std::collections::{HashMap, HashSet};

use semantic_agent_schema_domain::{
    Change, ChangeOp, ChangedPosition, ContentHash, Judgment, OperationKind, OperationRecord,
    Pointer, Verdict,
};
use serde_json::Value;

/// 記録の change 1 件と、その操作の id（`update:3` の形）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WriteChange {
    pub operation: String,
    pub change: Change,
}

/// 位置の最新の判定と、その判定を最後に参照した操作が判定した時点のハッシュ。
/// 参照した操作が記録に無いときは `origin` が `None` で、判定し直しが必要として扱う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LatestJudgment {
    pub judgment: Judgment,
    /// （判定した時点の内容のハッシュ、判定した時点の Concrete のハッシュ）。
    pub origin: Option<(ContentHash, ContentHash)>,
}

/// 変わった位置に付く印。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// 位置の変更が記録に無い（エディタで直した）。
    Unrecorded,
    /// 最新の判定が violated。
    Violated,
    /// 最新の判定が unverified。
    Unverified,
    /// 判定が無い。
    NotJudged,
    /// 判定した時点の内容か Concrete が、いまと違う。
    NeedsRejudging,
}

impl Mark {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Mark::Unrecorded => "記録に無い",
            Mark::Violated => "violated",
            Mark::Unverified => "unverified",
            Mark::NotJudged => "未判定",
            Mark::NeedsRejudging => "判定し直しが必要",
        }
    }
}

/// 位置の最新の判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownJudgment {
    pub verdict: Verdict,
    pub by: &'static str,
    pub reason: String,
}

/// 変わった位置 1 つの確認。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PositionReport {
    pub location: Pointer,
    pub op: ChangeOp,
    pub before: Option<String>,
    pub after: Option<String>,
    /// 記録の change の理由。記録が無ければ `None`。
    pub reason: Option<String>,
    /// 記録の change を書いた操作の id。
    pub operation: Option<String>,
    /// この change が直した violated の判定の理由。
    pub fixed_reason: Option<String>,
    pub judgment: Option<ShownJudgment>,
    pub marks: Vec<Mark>,
}

/// 印ごとの位置の数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub changed: usize,
    pub unrecorded: usize,
    pub violated: usize,
    pub unverified: usize,
    pub not_judged: usize,
    pub needs_rejudging: usize,
}

/// まとめるときの材料。
pub(super) struct Material<'a> {
    /// HEAD の内容といまの内容を比べて求めた、変わった位置。
    pub positions: &'a [ChangedPosition],
    /// いまの文書の JSON。
    pub now: &'a Value,
    /// 記録の change。新しい順。
    pub writes: &'a [WriteChange],
    /// 位置ごとの最新の判定。
    pub latest: &'a [LatestJudgment],
    /// change が結ぶ判定を引くための、記録の判定。
    pub pool: &'a [Judgment],
    /// いまの内容に対する検証か判定の操作が持つ、判定を受け取っていない組の位置。そういう操作が無ければ `None`。
    pub unjudged: Option<&'a HashSet<String>>,
    pub document_hash: &'a ContentHash,
    pub concrete_hash: &'a ContentHash,
}

/// 変わった位置ごとに、記録と判定を結び付け、印を付ける。
pub(super) fn summarize(material: &Material<'_>) -> (Vec<PositionReport>, Counts) {
    let reports: Vec<PositionReport> = material
        .positions
        .iter()
        .map(|position| report_of(position, material))
        .collect();
    let count = |mark: Mark| {
        reports
            .iter()
            .filter(|report| report.marks.contains(&mark))
            .count()
    };
    let counts = Counts {
        changed: reports.len(),
        unrecorded: count(Mark::Unrecorded),
        violated: count(Mark::Violated),
        unverified: count(Mark::Unverified),
        not_judged: count(Mark::NotJudged),
        needs_rejudging: count(Mark::NeedsRejudging),
    };
    (reports, counts)
}

fn report_of(position: &ChangedPosition, material: &Material<'_>) -> PositionReport {
    let recorded = recorded_change(position, material);
    let latest = material
        .latest
        .iter()
        .find(|found| found.judgment.target().instance_location() == &position.location);
    let mut marks = Vec::new();
    if recorded.is_none() {
        marks.push(Mark::Unrecorded);
    }
    match latest {
        Some(found) => {
            match found.judgment.verdict() {
                Verdict::Violated => marks.push(Mark::Violated),
                Verdict::Unverified => marks.push(Mark::Unverified),
                Verdict::Verified => {}
            }
            let current = found.origin.as_ref().is_some_and(|(document, concrete)| {
                document == material.document_hash && concrete == material.concrete_hash
            });
            if !current {
                marks.push(Mark::NeedsRejudging);
            }
        }
        None => {
            let waiting = material
                .unjudged
                .is_none_or(|locations| locations.contains(position.location.as_str()));
            if waiting {
                marks.push(Mark::NotJudged);
            }
        }
    }
    PositionReport {
        location: position.location.clone(),
        op: position.op,
        before: position.before.clone(),
        after: position.after.clone(),
        reason: recorded.map(|found| found.change.reason().as_str().to_owned()),
        operation: recorded.map(|found| found.operation.clone()),
        fixed_reason: recorded
            .and_then(|found| found.change.fixed())
            .and_then(|id| material.pool.iter().find(|judgment| &judgment.id() == id))
            .map(|judgment| judgment.reason().to_owned()),
        judgment: latest.map(|found| ShownJudgment {
            verdict: found.judgment.verdict(),
            by: found.judgment.by().as_str(),
            reason: found.judgment.reason().to_owned(),
        }),
        marks,
    }
}

/// 位置の変更を、記録の change に結ぶ。新しい change から、その位置か祖先の位置の change を順に見て、
/// その change が残した値が、いまの値と同じ最初のものを返す。どれも合わなければ、記録に無い変更である。
fn recorded_change<'a>(
    position: &ChangedPosition,
    material: &'a Material<'_>,
) -> Option<&'a WriteChange> {
    let now = material.now.pointer(position.location.as_str());
    material.writes.iter().find(|found| {
        let at = found.change.instance_location().as_str();
        let Some(rest) = position.location.as_str().strip_prefix(at) else {
            return false;
        };
        if !(rest.is_empty() || rest.starts_with('/')) {
            return false;
        }
        let left = found
            .change
            .after()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        left.as_ref().and_then(|value| value.pointer(rest)) == now
    })
}

/// 従う文書の、Concrete を直したあとの判定の状況。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FollowerCounts {
    /// 判定し直していない組の数。
    pub not_rejudged: usize,
    /// violated から verified に変わった組の数（rule を緩めた疑い）。
    pub relaxed: usize,
}

/// 従う文書の判定し直しの状況を、記録から数える。`judged` は従う文書の判定の操作で、古い順。
/// `current` はいまの Concrete のハッシュ。
/// - 判定し直していない組：文書ごとに、最後の判定の操作が古い Concrete のものなら、その操作の判定の数
/// - 緩めた疑い：同じ rule ・ 位置 ・ 値の組で、古い Concrete では violated、いまの Concrete では verified
pub(super) fn follower_counts(judged: &[OperationRecord], current: &ContentHash) -> FollowerCounts {
    let mut paths: Vec<&str> = judged.iter().map(|op| op.path.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    let mut counts = FollowerCounts::default();
    for path in paths {
        let own: Vec<&OperationRecord> = judged
            .iter()
            .filter(|op| op.kind == OperationKind::Judge && op.path.as_str() == path)
            .collect();
        if let Some(last) = own.last().filter(|op| &op.concrete_hash != current) {
            counts.not_rejudged += last.judgments.len();
        }
        counts.relaxed += relaxed_pairs(&own, current);
    }
    counts
}

type PairKey = (String, String);

fn relaxed_pairs(own: &[&OperationRecord], current: &ContentHash) -> usize {
    let mut old: HashMap<PairKey, (Verdict, [u8; 32])> = HashMap::new();
    let mut new: HashMap<PairKey, (Verdict, [u8; 32])> = HashMap::new();
    for op in own {
        let side = if &op.concrete_hash == current {
            &mut new
        } else {
            &mut old
        };
        for judgment in &op.judgments {
            let target = judgment.target();
            side.insert(
                (
                    target.rule_id().to_owned(),
                    target.instance_location().as_str().to_owned(),
                ),
                (judgment.verdict(), *target.value_digest()),
            );
        }
    }
    new.iter()
        .filter(|(key, (verdict, value))| {
            *verdict == Verdict::Verified
                && old
                    .get(*key)
                    .is_some_and(|before| before.0 == Verdict::Violated && &before.1 == value)
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use semantic_agent_schema_domain::{
        JudgedBy, JudgmentTarget, OperationId, Path, Reason, Timestamp,
    };
    use serde_json::json;

    fn pointer(text: &str) -> Pointer {
        Pointer::new(text).unwrap()
    }

    fn position(location: &str, op: ChangeOp) -> ChangedPosition {
        ChangedPosition {
            location: pointer(location),
            op,
            before: None,
            after: None,
        }
    }

    fn judgment(location: &str, rule: &str, value: &[u8], verdict: Verdict) -> Judgment {
        let target = JudgmentTarget::new(
            ContentHash::of(b"query"),
            rule,
            Path::new("a.json").unwrap(),
            pointer(location),
            ContentHash::of(value),
        );
        Judgment::new(target, verdict, JudgedBy::Ai, "理由").unwrap()
    }

    fn write(operation: &str, change: Change) -> WriteChange {
        WriteChange {
            operation: operation.to_owned(),
            change,
        }
    }

    fn replaced(location: &str, after: &str) -> Change {
        Change::replace(
            pointer(location),
            "\"古い\"".to_owned(),
            after.to_owned(),
            Reason::new("直した理由"),
        )
    }

    fn hashes() -> (ContentHash, ContentHash) {
        (ContentHash::of(b"document"), ContentHash::of(b"concrete"))
    }

    fn latest(judgment: Judgment, current: bool) -> LatestJudgment {
        let (document, concrete) = hashes();
        let origin = if current {
            (document, concrete)
        } else {
            (ContentHash::of(b"older"), concrete)
        };
        LatestJudgment {
            judgment,
            origin: Some(origin),
        }
    }

    struct Inputs {
        positions: Vec<ChangedPosition>,
        now: Value,
        writes: Vec<WriteChange>,
        latest: Vec<LatestJudgment>,
        pool: Vec<Judgment>,
        unjudged: Option<HashSet<String>>,
    }

    impl Inputs {
        fn new(location: &str) -> Self {
            Self {
                positions: vec![position(location, ChangeOp::Replace)],
                now: json!({"title": "新しい", "start": "2026-02-15"}),
                writes: Vec::new(),
                latest: Vec::new(),
                pool: Vec::new(),
                unjudged: None,
            }
        }

        fn summarize(&self) -> (Vec<PositionReport>, Counts) {
            let (document, concrete) = hashes();
            summarize(&Material {
                positions: &self.positions,
                now: &self.now,
                writes: &self.writes,
                latest: &self.latest,
                pool: &self.pool,
                unjudged: self.unjudged.as_ref(),
                document_hash: &document,
                concrete_hash: &concrete,
            })
        }

        fn marks(&self) -> Vec<Mark> {
            self.summarize().0[0].marks.clone()
        }
    }

    #[test]
    fn 記録の_change_が_いまの値と合えば_理由と操作の_id_を結ぶ() {
        let mut inputs = Inputs::new("/title");
        inputs.writes = vec![write("update:3", replaced("/title", "\"新しい\""))];
        let (reports, _) = inputs.summarize();
        assert_eq!(
            (
                reports[0].reason.as_deref(),
                reports[0].operation.as_deref()
            ),
            (Some("直した理由"), Some("update:3"))
        );
    }

    #[test]
    fn 記録の_change_より後に手で直した位置は_記録に無い() {
        let mut inputs = Inputs::new("/title");
        inputs.writes = vec![write("update:3", replaced("/title", "\"別の値\""))];
        let (reports, counts) = inputs.summarize();
        assert_eq!(
            (
                reports[0].reason.clone(),
                reports[0].marks.contains(&Mark::Unrecorded),
                counts.unrecorded
            ),
            (None, true, 1)
        );
    }

    #[test]
    fn 記録に_change_が無い位置は_記録に無い() {
        let inputs = Inputs::new("/title");
        assert_eq!(inputs.marks()[0], Mark::Unrecorded);
    }

    #[test]
    fn 祖先の位置の_change_が残した値が合えば_その理由を結ぶ() {
        let mut inputs = Inputs::new("/title");
        inputs.writes = vec![write(
            "create:2",
            Change::add(
                pointer(""),
                r#"{"title":"新しい","start":"2026-02-15"}"#.to_owned(),
                Reason::new("作る理由"),
            ),
        )];
        let (reports, _) = inputs.summarize();
        assert_eq!(reports[0].reason.as_deref(), Some("作る理由"));
    }

    #[test]
    fn 新しい_change_が合わなければ_古い_change_の理由を使う() {
        let mut inputs = Inputs::new("/title");
        inputs.writes = vec![
            write("update:5", replaced("/title", "\"途中の値\"")),
            write("update:3", replaced("/title", "\"新しい\"")),
        ];
        let (reports, _) = inputs.summarize();
        assert_eq!(reports[0].operation.as_deref(), Some("update:3"));
    }

    #[test]
    fn 消した位置は_記録の_remove_と合う() {
        let mut inputs = Inputs::new("/gone");
        inputs.positions = vec![position("/gone", ChangeOp::Remove)];
        inputs.writes = vec![write(
            "update:4",
            Change::remove(pointer("/gone"), "1".to_owned(), Reason::new("消す")),
        )];
        let (reports, _) = inputs.summarize();
        assert_eq!(reports[0].operation.as_deref(), Some("update:4"));
    }

    #[test]
    fn 直した_violated_の判定の理由を_change_から引く() {
        let violated = judgment("/title", "r", b"1", Verdict::Violated);
        let mut inputs = Inputs::new("/title");
        inputs.writes = vec![write(
            "update:3",
            replaced("/title", "\"新しい\"").fixing(violated.id()),
        )];
        inputs.pool = vec![violated];
        let (reports, _) = inputs.summarize();
        assert_eq!(reports[0].fixed_reason.as_deref(), Some("理由"));
    }

    fn recorded(inputs: &mut Inputs) {
        inputs.writes = vec![write("update:3", replaced("/title", "\"新しい\""))];
    }

    #[test]
    fn 判定が_verified_で内容も_concrete_も同じなら_印は無い() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![latest(
            judgment("/title", "r", b"1", Verdict::Verified),
            true,
        )];
        assert_eq!(inputs.marks(), []);
    }

    #[test]
    fn 判定が_violated_なら_violated_の印() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![latest(
            judgment("/title", "r", b"1", Verdict::Violated),
            true,
        )];
        assert_eq!(inputs.marks(), [Mark::Violated]);
    }

    #[test]
    fn 判定が_unverified_なら_unverified_の印() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![latest(
            judgment("/title", "r", b"1", Verdict::Unverified),
            true,
        )];
        assert_eq!(inputs.marks(), [Mark::Unverified]);
    }

    #[test]
    fn 判定した時点の内容がいまと違えば_判定し直しが必要() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![latest(
            judgment("/title", "r", b"1", Verdict::Verified),
            false,
        )];
        assert_eq!(inputs.marks(), [Mark::NeedsRejudging]);
    }

    #[test]
    fn 判定した時点の_concrete_がいまと違えば_判定し直しが必要() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![LatestJudgment {
            judgment: judgment("/title", "r", b"1", Verdict::Verified),
            origin: Some((hashes().0, ContentHash::of(b"older concrete"))),
        }];
        assert_eq!(inputs.marks(), [Mark::NeedsRejudging]);
    }

    #[test]
    fn 判定を参照した操作が記録に無ければ_判定し直しが必要() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.latest = vec![LatestJudgment {
            judgment: judgment("/title", "r", b"1", Verdict::Verified),
            origin: None,
        }];
        assert_eq!(inputs.marks(), [Mark::NeedsRejudging]);
    }

    #[test]
    fn 判定が無く_いまの内容の検証が無ければ_未判定() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        assert_eq!(inputs.marks(), [Mark::NotJudged]);
    }

    #[test]
    fn 判定が無く_いまの内容の検証が受け取っていない組の位置なら_未判定() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.unjudged = Some(HashSet::from(["/title".to_owned()]));
        assert_eq!(inputs.marks(), [Mark::NotJudged]);
    }

    #[test]
    fn 判定が無くても_検証が組を求めなかった位置は_印が無い() {
        let mut inputs = Inputs::new("/title");
        recorded(&mut inputs);
        inputs.unjudged = Some(HashSet::new());
        assert_eq!(inputs.marks(), []);
    }

    #[test]
    fn 記録が無く_判定も無ければ_記録に無いと未判定の両方の印() {
        let inputs = Inputs::new("/title");
        assert_eq!(inputs.marks(), [Mark::Unrecorded, Mark::NotJudged]);
    }

    #[test]
    fn 変わった位置が無ければ_数はすべて_0() {
        let mut inputs = Inputs::new("/title");
        inputs.positions = Vec::new();
        assert_eq!(inputs.summarize(), (Vec::new(), Counts::default()));
    }

    #[test]
    fn 印ごとの位置の数を数える() {
        let mut inputs = Inputs::new("/title");
        inputs.positions = vec![
            position("/title", ChangeOp::Replace),
            position("/start", ChangeOp::Replace),
        ];
        inputs.writes = vec![write("update:3", replaced("/title", "\"新しい\""))];
        inputs.latest = vec![latest(
            judgment("/title", "r", b"1", Verdict::Violated),
            true,
        )];
        let (_, counts) = inputs.summarize();
        assert_eq!(
            counts,
            Counts {
                changed: 2,
                unrecorded: 1,
                violated: 1,
                unverified: 0,
                not_judged: 1,
                needs_rejudging: 0,
            }
        );
    }

    fn judge_op(path: &str, concrete: &[u8], judgments: Vec<Judgment>) -> OperationRecord {
        OperationRecord {
            id: OperationId::new("judge:1").unwrap(),
            kind: OperationKind::Judge,
            path: Path::new(path).unwrap(),
            schema_id: "urn:test:c:v1".to_owned(),
            concrete_hash: ContentHash::of(concrete),
            document_hash: ContentHash::of(b"d"),
            at: Timestamp(0),
            intent_hash: None,
            confirmed_at: None,
            changes: Vec::new(),
            violations: Vec::new(),
            judgments,
            unjudged: Vec::new(),
        }
    }

    #[test]
    fn 最後の判定が古い_concrete_のものなら_その判定の数だけ_判定し直していない() {
        let ops = vec![judge_op(
            "a.json",
            b"old",
            vec![
                judgment("/a", "r", b"1", Verdict::Verified),
                judgment("/b", "r", b"1", Verdict::Verified),
            ],
        )];
        assert_eq!(
            follower_counts(&ops, &ContentHash::of(b"new")),
            FollowerCounts {
                not_rejudged: 2,
                relaxed: 0
            }
        );
    }

    #[test]
    fn いまの_concrete_で判定し直した文書は_数えない() {
        let ops = vec![
            judge_op(
                "a.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
            judge_op(
                "a.json",
                b"new",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
        ];
        assert_eq!(
            follower_counts(&ops, &ContentHash::of(b"new")),
            FollowerCounts::default()
        );
    }

    #[test]
    fn 同じ値で_violated_から_verified_になった組は_緩めた疑い() {
        let ops = vec![
            judge_op(
                "a.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Violated)],
            ),
            judge_op(
                "a.json",
                b"new",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
        ];
        assert_eq!(follower_counts(&ops, &ContentHash::of(b"new")).relaxed, 1);
    }

    #[test]
    fn 値が変わって_verified_になった組は_緩めた疑いに数えない() {
        let ops = vec![
            judge_op(
                "a.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Violated)],
            ),
            judge_op(
                "a.json",
                b"new",
                vec![judgment("/a", "r", b"2", Verdict::Verified)],
            ),
        ];
        assert_eq!(follower_counts(&ops, &ContentHash::of(b"new")).relaxed, 0);
    }

    #[test]
    fn verified_から_violated_になった組は_緩めた疑いに数えない() {
        let ops = vec![
            judge_op(
                "a.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
            judge_op(
                "a.json",
                b"new",
                vec![judgment("/a", "r", b"1", Verdict::Violated)],
            ),
        ];
        assert_eq!(follower_counts(&ops, &ContentHash::of(b"new")).relaxed, 0);
    }

    #[test]
    fn 文書ごとに別々に数える() {
        let ops = vec![
            judge_op(
                "a.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
            judge_op(
                "b.json",
                b"old",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
            judge_op(
                "b.json",
                b"new",
                vec![judgment("/a", "r", b"1", Verdict::Verified)],
            ),
        ];
        assert_eq!(
            follower_counts(&ops, &ContentHash::of(b"new")),
            FollowerCounts {
                not_rejudged: 1,
                relaxed: 0
            }
        );
    }
}
