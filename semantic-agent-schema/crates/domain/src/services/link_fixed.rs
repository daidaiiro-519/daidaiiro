use crate::values::change::Change;
use crate::values::judgment::{Judgment, Verdict};

/// 直した違反を結ぶ。update で変わった位置ごとに、同じ位置の最新の判定が violated なら、その判定を change に結ぶ。
/// `latest` は、位置ごとの最新の判定である（application が記録から読んで渡す）。
/// violated でない判定（verified ・ unverified）や、同じ位置に判定が無い change は、そのまま返す。
/// このサービスはポートを呼ばない。渡された判定で決める。
pub fn link_fixed_violations(changes: Vec<Change>, latest: &[Judgment]) -> Vec<Change> {
    changes
        .into_iter()
        .map(|change| {
            let violated = latest.iter().find(|judgment| {
                judgment.verdict() == Verdict::Violated
                    && judgment.target().instance_location() == change.instance_location()
            });
            match violated {
                Some(judgment) => change.fixing(judgment.id()),
                None => change,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::hash::ContentHash;
    use crate::values::judgment::JudgedBy;
    use crate::values::judgment_target::JudgmentTarget;
    use crate::values::path::Path;
    use crate::values::pointer::Pointer;
    use crate::values::reason::Reason;

    fn at(location: &str) -> Pointer {
        Pointer::new(location).unwrap()
    }

    fn change(location: &str) -> Change {
        Change::replace(
            at(location),
            "1".to_owned(),
            "2".to_owned(),
            Reason::new("直す"),
        )
    }

    fn judgment(location: &str, verdict: Verdict) -> Judgment {
        let target = JudgmentTarget::new(
            ContentHash::of(b"q"),
            "r",
            Path::new("a.json").unwrap(),
            at(location),
            ContentHash::of(b"v"),
        );
        Judgment::new(target, verdict, JudgedBy::Ai, "理由").unwrap()
    }

    /// 結ばれた判定の id（結ばれなければ `None`）の並び。
    fn fixed_ids(changes: &[Change]) -> Vec<Option<String>> {
        changes
            .iter()
            .map(|change| change.fixed().map(ToString::to_string))
            .collect()
    }

    // 同じ位置の最新の判定 × 結ぶか（デシジョンテーブル）
    //   violated                  → 結ぶ
    //   verified                  → 結ばない（最新が verified なら、前の violated は直済み）
    //   unverified                → 結ばない
    //   別の位置の violated だけ  → 結ばない
    //   判定が無い                → 結ばない

    #[test]
    fn 同じ位置の最新が_violated_なら_その判定を結ぶ() {
        let violated = judgment("/title", Verdict::Violated);
        let linked = link_fixed_violations(vec![change("/title")], std::slice::from_ref(&violated));
        assert_eq!(fixed_ids(&linked), vec![Some(violated.id().to_string())]);
    }

    #[test]
    fn 同じ位置の最新が_verified_なら_結ばない() {
        let linked = link_fixed_violations(
            vec![change("/title")],
            &[judgment("/title", Verdict::Verified)],
        );
        assert_eq!(fixed_ids(&linked), vec![None]);
    }

    #[test]
    fn 同じ位置の最新が_unverified_なら_結ばない() {
        let linked = link_fixed_violations(
            vec![change("/title")],
            &[judgment("/title", Verdict::Unverified)],
        );
        assert_eq!(fixed_ids(&linked), vec![None]);
    }

    #[test]
    fn 別の位置の_violated_だけなら_結ばない() {
        let linked = link_fixed_violations(
            vec![change("/title")],
            &[judgment("/body", Verdict::Violated)],
        );
        assert_eq!(fixed_ids(&linked), vec![None]);
    }

    #[test]
    fn 同じ位置に判定が無ければ_結ばない() {
        let linked = link_fixed_violations(vec![change("/title")], &[]);
        assert_eq!(fixed_ids(&linked), vec![None]);
    }

    #[test]
    fn 位置ごとに決め_結ばない_change_も順を保って返す() {
        let violated = judgment("/b", Verdict::Violated);
        let linked = link_fixed_violations(
            vec![change("/a"), change("/b"), change("/c")],
            &[judgment("/a", Verdict::Verified), violated.clone()],
        );
        assert_eq!(
            fixed_ids(&linked),
            vec![None, Some(violated.id().to_string()), None]
        );
    }
}
