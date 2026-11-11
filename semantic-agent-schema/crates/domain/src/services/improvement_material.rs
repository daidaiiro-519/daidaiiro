//! ドメインサービス「改善の材料を集める」。いまの Concrete の判定だけを、x-prompt の位置ごとにまとめる。
//! ポートは呼ばない。記録から読んだ判定と、文書のいまの状態は、呼び出し側が渡す。

use std::collections::HashMap;

use crate::services::request_material::shown;
use crate::values::judgment::{Judgment, Verdict};
use crate::values::path::Path;
use crate::values::pointer::Pointer;
use crate::values::request_material::ImprovementFinding;

/// x-prompt を持つ位置と、その位置の rule の id。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubschemaRules {
    /// Concrete の側の位置（`#` から始まる JSON Pointer）。
    pub keyword_location: String,
    pub rule_ids: Vec<String>,
}

/// 記録にある判定の文書の、いまの状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentNow {
    /// 文書があり、同じ Concrete に従い、判定した位置に値がある。値は JSON を 1 行にした文字列。
    Present { value: String },
    /// 文書がいまは無い。
    Absent,
    /// 文書はあるが、判定した位置がいまは無い（値が別の位置へ移った）。
    Moved,
    /// 別の Concrete に従う（`$schema` が読めないときは空の文字列）。
    OtherConcrete(String),
}

/// 集めなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    Absent,
    Moved,
    OtherConcrete(String),
}

/// 集めなかった文書 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedDocument {
    pub path: Path,
    pub reason: SkipReason,
}

/// x-prompt の位置 1 件にまとめた判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionFindings {
    pub keyword_location: String,
    /// Concrete を Abstract で判定した violated と、その reason（書き直しの手がかり）。
    pub concrete_violated: Vec<ImprovementFinding>,
    /// 従う文書の unverified と、いまの値と reason。
    pub unverified: Vec<ImprovementFinding>,
}

/// 集めた材料。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImprovementMaterial {
    /// 集めたものがある位置だけ。`subschemas` の順で、位置に当たらないものは最後。
    pub positions: Vec<PositionFindings>,
    /// 集めなかった文書。最初に見つけた順に、path と理由の組ごとに 1 件。
    pub skipped: Vec<SkippedDocument>,
}

impl ImprovementMaterial {
    /// 改善の材料が 1 件も無いか。集めなかった文書は材料でない。
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }
}

/// Concrete の判定の位置（Concrete の文書の中の JSON Pointer）から、x-prompt を持つサブスキーマの位置を求める。
/// 最初の `x-prompt` の要素の手前までがサブスキーマで、`x-prompt` が無ければ位置そのものを指す。
fn keyword_location_of(location: &str) -> String {
    let mut head = String::from("#");
    for token in location.split('/').skip(1) {
        if token == "x-prompt" {
            break;
        }
        head.push('/');
        head.push_str(token);
    }
    head
}

/// 改善の材料を集める。
///
/// - `concrete_judgments`：いまの Concrete（内容のハッシュ）を、Abstract で判定した判定。violated だけを使う。
/// - `document_judgments`：いまの Concrete のハッシュの操作が参照した、従う文書の判定。同じ文書 ・ 位置 ・ rule は最新だけを使い、unverified だけを使う。
///   いまの Concrete のハッシュ以外の判定を渡さない（直した前の Concrete の判定は、呼び出し側が引かない）。
/// - `now`：文書の path と位置から、文書のいまの状態。無い ・ 移った ・ 別の Concrete に従う文書は、集めずに `skipped` に残す。
pub fn gather_improvement_material<F>(
    concrete_path: &Path,
    concrete_judgments: &[Judgment],
    document_judgments: &[Judgment],
    subschemas: &[SubschemaRules],
    now: F,
) -> ImprovementMaterial
where
    F: Fn(&Path, &Pointer) -> DocumentNow,
{
    let mut positions: Vec<PositionFindings> = Vec::new();
    for judgment in concrete_judgments
        .iter()
        .filter(|judgment| judgment.verdict() == Verdict::Violated)
    {
        let target = judgment.target();
        let finding = ImprovementFinding {
            document: concrete_path.as_str().to_owned(),
            instance_location: target.instance_location().as_str().to_owned(),
            rule: target.rule_id().to_owned(),
            value: None,
            reason: judgment.reason().to_owned(),
        };
        slot(
            &mut positions,
            keyword_location_of(target.instance_location().as_str()),
        )
        .concrete_violated
        .push(finding);
    }
    let mut skipped: Vec<SkippedDocument> = Vec::new();
    for judgment in latest_unverified(document_judgments) {
        let target = judgment.target();
        let Some(owner) = subschemas
            .iter()
            .find(|sub| sub.rule_ids.iter().any(|id| id == target.rule_id()))
        else {
            continue;
        };
        match now(target.path(), target.instance_location()) {
            DocumentNow::Present { value } => slot(&mut positions, owner.keyword_location.clone())
                .unverified
                .push(ImprovementFinding {
                    document: target.path().as_str().to_owned(),
                    instance_location: target.instance_location().as_str().to_owned(),
                    rule: target.rule_id().to_owned(),
                    value: Some(value),
                    reason: judgment.reason().to_owned(),
                }),
            other => {
                let reason = match other {
                    DocumentNow::Absent => SkipReason::Absent,
                    DocumentNow::Moved => SkipReason::Moved,
                    DocumentNow::OtherConcrete(id) => SkipReason::OtherConcrete(id),
                    DocumentNow::Present { .. } => continue,
                };
                let known = skipped
                    .iter()
                    .any(|item| item.path == *target.path() && item.reason == reason);
                if !known {
                    skipped.push(SkippedDocument {
                        path: target.path().clone(),
                        reason,
                    });
                }
            }
        }
    }
    let rank = |location: &str| {
        subschemas
            .iter()
            .position(|sub| sub.keyword_location == location)
            .unwrap_or(usize::MAX)
    };
    positions.sort_by_key(|position| rank(&position.keyword_location));
    ImprovementMaterial { positions, skipped }
}

/// `positions` の中の、その位置の項目。無ければ足す。
fn slot(positions: &mut Vec<PositionFindings>, keyword_location: String) -> &mut PositionFindings {
    let index = match positions
        .iter()
        .position(|position| position.keyword_location == keyword_location)
    {
        Some(index) => index,
        None => {
            positions.push(PositionFindings {
                keyword_location,
                concrete_violated: Vec::new(),
                unverified: Vec::new(),
            });
            positions.len() - 1
        }
    };
    &mut positions[index]
}

/// 同じ文書 ・ 同じ位置 ・ 同じ rule の判定は、渡された順で最後のものだけを使い、そのうち unverified のものを返す
/// （文書の値を直して別の判定が付いたあとの、前の値の判定は使わない）。
fn latest_unverified(judgments: &[Judgment]) -> Vec<&Judgment> {
    let key = |judgment: &Judgment| {
        let target = judgment.target();
        (
            target.path().as_str().to_owned(),
            target.instance_location().as_str().to_owned(),
            target.rule_id().to_owned(),
        )
    };
    let mut last: HashMap<(String, String, String), usize> = HashMap::new();
    for (index, judgment) in judgments.iter().enumerate() {
        last.insert(key(judgment), index);
    }
    judgments
        .iter()
        .enumerate()
        .filter(|(index, judgment)| {
            last.get(&key(judgment)) == Some(index) && judgment.verdict() == Verdict::Unverified
        })
        .map(|(_, judgment)| judgment)
        .collect()
}

/// 文書のいまの値を、依頼に書く 1 行の文字列にする。位置に値が無ければ `None`。
pub fn value_now(root: &serde_json::Value, location: &Pointer) -> Option<String> {
    root.pointer(location.as_str())
        .map(|value| shown(Some(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::hash::ContentHash;
    use crate::values::judgment::JudgedBy;
    use crate::values::judgment_target::JudgmentTarget;

    fn target(path: &str, location: &str, rule: &str, value: &[u8]) -> JudgmentTarget {
        JudgmentTarget::new(
            ContentHash::of(b"query"),
            rule,
            Path::new(path).unwrap(),
            Pointer::new(location).unwrap(),
            ContentHash::of(value),
        )
    }

    fn judged(target: JudgmentTarget, verdict: Verdict, reason: &str) -> Judgment {
        Judgment::new(target, verdict, JudgedBy::Ai, reason).unwrap()
    }

    fn subschemas() -> Vec<SubschemaRules> {
        vec![
            SubschemaRules {
                keyword_location: "#".to_owned(),
                rule_ids: vec![],
            },
            SubschemaRules {
                keyword_location: "#/properties/title".to_owned(),
                rule_ids: vec!["title-what".to_owned()],
            },
            SubschemaRules {
                keyword_location: "#/properties/end".to_owned(),
                rule_ids: vec!["end-after".to_owned()],
            },
        ]
    }

    fn concrete_path() -> Path {
        Path::new("schemas/plan.json").unwrap()
    }

    fn gathered(
        concrete: &[Judgment],
        documents: &[Judgment],
        now: impl Fn(&Path, &Pointer) -> DocumentNow,
    ) -> ImprovementMaterial {
        gather_improvement_material(&concrete_path(), concrete, documents, &subschemas(), now)
    }

    fn present(_: &Path, _: &Pointer) -> DocumentNow {
        DocumentNow::Present {
            value: "\"春の計画\"".to_owned(),
        }
    }

    #[test]
    fn いまの_concrete_の_violated_は_位置ごとにまとまり_reason_を持つ() {
        let concrete = judged(
            target(
                "schemas/plan.json",
                "/properties/title/x-prompt/meaning",
                "meaning-domain",
                b"m",
            ),
            Verdict::Violated,
            "いいえ。業務の言葉でない",
        );
        let material = gathered(&[concrete], &[], present);
        assert_eq!(
            material.positions,
            vec![PositionFindings {
                keyword_location: "#/properties/title".to_owned(),
                concrete_violated: vec![ImprovementFinding {
                    document: "schemas/plan.json".to_owned(),
                    instance_location: "/properties/title/x-prompt/meaning".to_owned(),
                    rule: "meaning-domain".to_owned(),
                    value: None,
                    reason: "いいえ。業務の言葉でない".to_owned(),
                }],
                unverified: vec![],
            }]
        );
    }

    #[test]
    fn concrete_の_verified_は_集めない() {
        let concrete = judged(
            target("schemas/plan.json", "/x-prompt/meaning", "r", b"m"),
            Verdict::Verified,
            "はい",
        );
        assert!(gathered(&[concrete], &[], present).is_empty());
    }

    #[test]
    fn 従う文書の_unverified_は_rule_を持つ位置にまとまり_いまの値と_reason_を持つ() {
        let document = judged(
            target("plan.json", "/title", "title-what", b"v"),
            Verdict::Unverified,
            "題名が何をするのか決められない",
        );
        let material = gathered(&[], &[document], present);
        assert_eq!(
            material.positions,
            vec![PositionFindings {
                keyword_location: "#/properties/title".to_owned(),
                concrete_violated: vec![],
                unverified: vec![ImprovementFinding {
                    document: "plan.json".to_owned(),
                    instance_location: "/title".to_owned(),
                    rule: "title-what".to_owned(),
                    value: Some("\"春の計画\"".to_owned()),
                    reason: "題名が何をするのか決められない".to_owned(),
                }],
            }]
        );
    }

    #[test]
    fn 従う文書の_verified_と_violated_は_集めない() {
        let judgments = [
            judged(
                target("plan.json", "/title", "title-what", b"1"),
                Verdict::Verified,
                "はい",
            ),
            judged(
                target("plan.json", "/end", "end-after", b"2"),
                Verdict::Violated,
                "いいえ",
            ),
        ];
        assert!(gathered(&[], &judgments, present).is_empty());
    }

    #[test]
    fn 同じ対象を判定し直して_verified_になったら_unverified_は集めない() {
        let same = target("plan.json", "/title", "title-what", b"v");
        let judgments = [
            judged(same.clone(), Verdict::Unverified, "決められない"),
            judged(same, Verdict::Verified, "はい"),
        ];
        assert!(gathered(&[], &judgments, present).is_empty());
    }

    #[test]
    fn 位置は_subschemas_の順に並ぶ() {
        let judgments = [
            judged(
                target("plan.json", "/end", "end-after", b"1"),
                Verdict::Unverified,
                "a",
            ),
            judged(
                target("plan.json", "/title", "title-what", b"2"),
                Verdict::Unverified,
                "b",
            ),
        ];
        let order: Vec<String> = gathered(&[], &judgments, present)
            .positions
            .into_iter()
            .map(|position| position.keyword_location)
            .collect();
        assert_eq!(order, ["#/properties/title", "#/properties/end"]);
    }

    #[test]
    fn 文書がいまは無いとき_集めず_無いと残す() {
        let document = judged(
            target("gone.json", "/title", "title-what", b"v"),
            Verdict::Unverified,
            "a",
        );
        let material = gathered(&[], &[document], |_, _| DocumentNow::Absent);
        assert_eq!(
            (material.is_empty(), material.skipped),
            (
                true,
                vec![SkippedDocument {
                    path: Path::new("gone.json").unwrap(),
                    reason: SkipReason::Absent
                }]
            )
        );
    }

    #[test]
    fn 判定した位置が移ったとき_集めず_移ったと残す() {
        let document = judged(
            target("moved.json", "/title", "title-what", b"v"),
            Verdict::Unverified,
            "a",
        );
        let material = gathered(&[], &[document], |_, _| DocumentNow::Moved);
        assert_eq!(
            (material.is_empty(), material.skipped[0].reason.clone()),
            (true, SkipReason::Moved)
        );
    }

    #[test]
    fn 別の_concrete_に従う文書は_集めず_その_id_を残す() {
        let document = judged(
            target("other.json", "/title", "title-what", b"v"),
            Verdict::Unverified,
            "a",
        );
        let material = gathered(&[], &[document], |_, _| {
            DocumentNow::OtherConcrete("urn:example:memo:v1".to_owned())
        });
        assert_eq!(
            (material.is_empty(), material.skipped[0].reason.clone()),
            (
                true,
                SkipReason::OtherConcrete("urn:example:memo:v1".to_owned())
            )
        );
    }

    #[test]
    fn 同じ文書の同じ理由は_1件にまとまる() {
        let judgments = [
            judged(
                target("gone.json", "/title", "title-what", b"1"),
                Verdict::Unverified,
                "a",
            ),
            judged(
                target("gone.json", "/end", "end-after", b"2"),
                Verdict::Unverified,
                "b",
            ),
        ];
        let material = gathered(&[], &judgments, |_, _| DocumentNow::Absent);
        assert_eq!(material.skipped.len(), 1);
    }

    #[test]
    fn 文書が無いものが混じっても_いまある文書の_unverified_は集める() {
        let judgments = [
            judged(
                target("gone.json", "/title", "title-what", b"1"),
                Verdict::Unverified,
                "a",
            ),
            judged(
                target("plan.json", "/title", "title-what", b"2"),
                Verdict::Unverified,
                "b",
            ),
        ];
        let material = gathered(&[], &judgments, |path, _| {
            if path.as_str() == "gone.json" {
                DocumentNow::Absent
            } else {
                present(path, &Pointer::new("/title").unwrap())
            }
        });
        assert_eq!(
            (
                material.positions[0].unverified.len(),
                material.skipped.len()
            ),
            (1, 1)
        );
    }

    #[test]
    fn サブスキーマの位置は_x_prompt_の手前までで_x_prompt_を含む名前の欄は区別する() {
        assert_eq!(
            (
                keyword_location_of("/properties/x-prompt-note/x-prompt/rules/0"),
                keyword_location_of("/x-prompt/meaning"),
                keyword_location_of("/properties/a"),
            ),
            (
                "#/properties/x-prompt-note".to_owned(),
                "#".to_owned(),
                "#/properties/a".to_owned()
            )
        );
    }

    #[test]
    fn 文書の値を直して別の判定が付いたら_前の値の_unverified_は集めない() {
        let judgments = [
            judged(
                target("plan.json", "/title", "title-what", b"old"),
                Verdict::Unverified,
                "前の値で決められない",
            ),
            judged(
                target("plan.json", "/title", "title-what", b"new"),
                Verdict::Verified,
                "はい",
            ),
        ];
        assert!(gathered(&[], &judgments, present).is_empty());
    }

    #[test]
    fn 最新が_unverified_なら_前の値の判定があっても最新の理由を集める() {
        let judgments = [
            judged(
                target("plan.json", "/title", "title-what", b"old"),
                Verdict::Verified,
                "はい",
            ),
            judged(
                target("plan.json", "/title", "title-what", b"new"),
                Verdict::Unverified,
                "いまの値で決められない",
            ),
        ];
        let reasons: Vec<String> = gathered(&[], &judgments, present).positions[0]
            .unverified
            .iter()
            .map(|finding| finding.reason.clone())
            .collect();
        assert_eq!(reasons, ["いまの値で決められない"]);
    }
}
