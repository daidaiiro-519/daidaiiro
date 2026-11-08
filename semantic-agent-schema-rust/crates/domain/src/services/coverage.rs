use crate::values::concrete::RulePair;
use crate::values::judgment::{Judgment, Verdict};
use crate::values::judgment_target::JudgmentTarget;

/// 網羅の状況。適用される組のうち、判定が在る組の数 ・ 違反の数 ・ 判定が無い組。
/// 件数は、組と判定から、その場で導いた値である。どこにも保存しない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    judged_count: usize,
    violated_count: usize,
    unjudged: Vec<RulePair>,
}

impl Coverage {
    /// 判定が在る組の数（違反を含む）。
    pub fn judged_count(&self) -> usize {
        self.judged_count
    }

    /// 判定が在る組のうち、verdict が violated の数。
    pub fn violated_count(&self) -> usize {
        self.violated_count
    }

    /// 判定が無い組の数。
    pub fn unjudged_count(&self) -> usize {
        self.unjudged.len()
    }

    /// 判定が無い組。判定を求める組である。
    pub fn unjudged_pairs(&self) -> &[RulePair] {
        &self.unjudged
    }
}

/// 網羅を求める。適用される組（`entries`。組と、その対象）ごとに、同じ対象の判定を `find` で探す。
/// 判定が無い組が、判定を求める組になる。Concrete や文書が変わると対象が変わり、前の判定は見つからない。
/// 同じ対象の判定が複数在るときに、どれを使うかは `find` が決める。
pub fn require_coverage<'a>(
    entries: &[(RulePair, JudgmentTarget)],
    find: impl Fn(&JudgmentTarget) -> Option<&'a Judgment>,
) -> Coverage {
    let mut judged = 0;
    let mut violated = 0;
    let mut unjudged = Vec::new();
    for (pair, target) in entries {
        match find(target) {
            Some(judgment) => {
                judged += 1;
                violated += usize::from(judgment.verdict() == Verdict::Violated);
            }
            None => unjudged.push(pair.clone()),
        }
    }
    Coverage {
        judged_count: judged,
        violated_count: violated,
        unjudged,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::values::hash::ContentHash;
    use crate::values::judgment::JudgedBy;
    use crate::values::path::Path;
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

    fn lookup(judgments: &[Judgment]) -> HashMap<&JudgmentTarget, &Judgment> {
        judgments.iter().map(|j| (j.target(), j)).collect()
    }

    #[test]
    fn 判定が無い組と_件数をその場で導く() {
        let entries = [
            entry("a", b"1"),
            entry("b", b"1"),
            entry("c", b"1"),
            entry("d", b"1"),
        ];
        let judgments = [
            judgment(&entries[0], Verdict::Verified),
            judgment(&entries[1], Verdict::Violated),
            judgment(&entries[2], Verdict::Unverified),
        ];
        let by_target = lookup(&judgments);
        let result = require_coverage(&entries, |s| by_target.get(s).copied());
        assert_eq!(result.judged_count(), 3);
        assert_eq!(result.violated_count(), 1);
        assert_eq!(result.unjudged_count(), 1);
        assert_eq!(result.unjudged_pairs(), [entries[3].0.clone()]);
    }

    #[test]
    fn 値が変わると_前の判定は見つからず_判定が無い組になる() {
        let before = entry("a", b"1");
        let after = entry("a", b"2");
        let judgments = [judgment(&before, Verdict::Verified)];
        let by_target = lookup(&judgments);
        let result = require_coverage(std::slice::from_ref(&after), |s| by_target.get(s).copied());
        assert_eq!(result.judged_count(), 0);
        assert_eq!(result.unjudged_pairs(), [after.0]);
    }

    #[test]
    fn 組が無ければ_件数はすべて_0() {
        let result = require_coverage(&[], |_| None);
        assert_eq!(
            (
                result.judged_count(),
                result.violated_count(),
                result.unjudged_count()
            ),
            (0, 0, 0)
        );
    }
}
