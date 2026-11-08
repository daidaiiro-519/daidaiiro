use std::collections::{HashMap, HashSet};

use crate::aggregates::document::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::values::concrete::{Concrete, RulePair};
use crate::values::hash::ContentHash;
use crate::values::judgment::{JudgedBy, Judgment, Verdict};
use crate::values::judgment_target::judgment_targets;
use crate::values::pointer::Pointer;

/// 受け取った判定 1 件。AI の response の judgments の 1 要素に当たる。
/// 受動的なデータなので、フィールドは公開する。照合は `receive_judgments` が行う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedJudgment {
    /// 判定した rule の id。
    pub rule_id: String,
    /// 判定した値の位置。
    pub instance_location: Pointer,
    pub verdict: Verdict,
    pub reason: String,
}

/// 判定を受け取る。受け取りの決まりを 1 か所に置く。
///
/// 1. `expected`（prompt が写した文書のハッシュ）が、いまの文書のハッシュと同じ。違えば `hash_mismatch`。
/// 2. `received_judgments` が、求めた組（`requested`）と過不足なく一致する。重なる答えも過とする。違えば `response_mismatch`。
/// 3. reason が空でない。空なら `response_mismatch`。
///
/// 通れば、組と同じ並びで、対象つきの判定を返す。判定は対象で識別するので、同じ判定を追記しても害がない。
pub fn receive_judgments(
    concrete: &Concrete,
    document: &Document,
    expected: &ContentHash,
    requested: Vec<RulePair>,
    received_judgments: &[ReceivedJudgment],
    by: JudgedBy,
) -> Result<Vec<Judgment>, Failure> {
    if expected != document.hash() {
        return Err(Failure::new(
            ErrorCode::HashMismatch,
            document.path().as_str(),
            format!(
                "{} の内容が prompt を受け取ったときから変わった（期待 {expected}、現在 {}）",
                document.path(),
                document.hash()
            ),
            "ドキュメントを読み直し、新しい prompt を依頼してから、その response でもう一度実行する",
        ));
    }
    let mut by_pair: HashMap<RulePair, &ReceivedJudgment> =
        HashMap::with_capacity(received_judgments.len());
    let mut excess: Vec<String> = Vec::new();
    let mut first_location: Option<Pointer> = None;
    for received in received_judgments {
        let pair = RulePair::new(received.rule_id.clone(), received.instance_location.clone());
        let requested_pair = requested.contains(&pair);
        if !requested_pair || by_pair.insert(pair, received).is_some() {
            excess.push(describe(&received.rule_id, &received.instance_location));
            first_location.get_or_insert_with(|| received.instance_location.clone());
        }
    }
    let answered: HashSet<&RulePair> = by_pair.keys().collect();
    let unanswered: Vec<&RulePair> = requested
        .iter()
        .filter(|pair| !answered.contains(pair))
        .collect();
    let missing: Vec<String> = unanswered
        .iter()
        .map(|pair| describe(pair.rule_id(), pair.instance_location()))
        .collect();
    if !excess.is_empty() || !missing.is_empty() {
        // 位置は、余計な組があればその最初のもの、無ければ答えが無い組の最初のもの。
        let location = first_location.or_else(|| {
            unanswered
                .first()
                .map(|pair| pair.instance_location().clone())
        });
        let failure = Failure::new(
            ErrorCode::ResponseMismatch,
            document.path().as_str(),
            format!(
                "response が求めた組と合わない（prompt に無い、または重なる組 {excess:?}、答えが無い組 {missing:?}）"
            ),
            "prompt をもう一度読み、求められた組だけに答える response を作って、同じコマンドをもう一度実行する",
        );
        return Err(match location {
            Some(location) => failure.with_instance_location(location),
            None => failure,
        });
    }
    judgment_targets(concrete, document, requested)?
        .into_iter()
        .filter_map(|(pair, target)| {
            by_pair.get(&pair).map(|received| {
                Judgment::new(target, received.verdict, by, &received.reason).map_err(|failure| {
                    Failure::new(
                        failure.code(),
                        document.path().as_str(),
                        format!(
                            "{}：{}",
                            describe(pair.rule_id(), pair.instance_location()),
                            failure.message()
                        ),
                        failure.next_action(),
                    )
                })
            })
        })
        .collect()
}

fn describe(rule: &str, location: &Pointer) -> String {
    format!("{rule}@{location}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::test_support::{concrete, rule};
    use crate::values::path::Path;

    const ID: &str = "urn:test:c:v1";
    const TEXT: &str = r#"{"p":"x","start":1}"#;

    fn schema() -> Concrete {
        let rules = vec![rule("r1", &["/start"], &[]), rule("r2", &[], &[])];
        Concrete::new(&concrete(ID, rules, vec![]), &[]).unwrap()
    }

    fn doc(text: &str) -> Document {
        Document::new(Path::new("a.json").unwrap(), text.as_bytes().to_vec())
    }

    fn pair(rule_id: &str, location: &str) -> RulePair {
        RulePair::new(rule_id.to_owned(), Pointer::new(location).unwrap())
    }

    fn received_judgment(rule_id: &str, location: &str, reason: &str) -> ReceivedJudgment {
        ReceivedJudgment {
            rule_id: rule_id.to_owned(),
            instance_location: Pointer::new(location).unwrap(),
            verdict: Verdict::Verified,
            reason: reason.to_owned(),
        }
    }

    fn requested() -> Vec<RulePair> {
        vec![pair("r1", "/p"), pair("r2", "/p")]
    }

    fn run(
        expected: &ContentHash,
        received_judgments: &[ReceivedJudgment],
    ) -> Result<Vec<Judgment>, Failure> {
        receive_judgments(
            &schema(),
            &doc(TEXT),
            expected,
            requested(),
            received_judgments,
            JudgedBy::Ai,
        )
    }

    #[test]
    fn 過不足のない答えは_対象つきの判定になる() {
        let document = doc(TEXT);
        let received_judgments = [
            received_judgment("r2", "/p", "二"),
            received_judgment("r1", "/p", "一"),
        ];
        let judgments = run(document.hash(), &received_judgments).unwrap();
        let reasons: Vec<&str> = judgments.iter().map(Judgment::reason).collect();
        assert_eq!(reasons, ["一", "二"]);
        assert_eq!(judgments[0].by(), JudgedBy::Ai);
        let made = judgment_targets(&schema(), &document, requested()).unwrap();
        assert_eq!(judgments[0].target(), &made[0].1);
        assert_eq!(judgments[1].target(), &made[1].1);
    }

    #[test]
    fn 文書のハッシュが違えば_hash_mismatch() {
        let stale = ContentHash::of(b"{}");
        let failure = run(
            &stale,
            &[
                received_judgment("r1", "/p", "a"),
                received_judgment("r2", "/p", "b"),
            ],
        )
        .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::HashMismatch);
        assert_eq!(failure.path(), "a.json");
        assert!(!failure.next_action().is_empty());
    }

    /// 表の 1 行。説明 ・ 答え。
    type Case = (&'static str, Vec<ReceivedJudgment>);

    fn rejected_with_wrong_code(cases: &[Case]) -> Vec<&'static str> {
        let hash = doc(TEXT).hash().clone();
        cases
            .iter()
            .filter(|(_, received_judgments)| {
                run(&hash, received_judgments).err().map(|f| f.code())
                    != Some(ErrorCode::ResponseMismatch)
            })
            .map(|(name, _)| *name)
            .collect()
    }

    #[test]
    fn 求めた組と合わない答えの表() {
        let cases: Vec<Case> = vec![
            (
                "答えが 1 件足りない",
                vec![received_judgment("r1", "/p", "a")],
            ),
            ("答えが無い", vec![]),
            (
                "prompt に無い位置",
                vec![
                    received_judgment("r1", "/p", "a"),
                    received_judgment("r2", "/p", "b"),
                    received_judgment("r2", "/q", "c"),
                ],
            ),
            (
                "prompt に無い rule",
                vec![
                    received_judgment("r1", "/p", "a"),
                    received_judgment("zz", "/p", "b"),
                ],
            ),
            (
                "同じ組に 2 回答える",
                vec![
                    received_judgment("r1", "/p", "a"),
                    received_judgment("r1", "/p", "b"),
                    received_judgment("r2", "/p", "c"),
                ],
            ),
            (
                "reason が空",
                vec![
                    received_judgment("r1", "/p", ""),
                    received_judgment("r2", "/p", "b"),
                ],
            ),
        ];
        assert_eq!(rejected_with_wrong_code(&cases), Vec::<&str>::new());
    }

    #[test]
    fn 文書が変わっていれば_答えが正しくても_受け取らない() {
        let changed = doc(r#"{"p":"y","start":1}"#);
        let received_judgments = [
            received_judgment("r1", "/p", "a"),
            received_judgment("r2", "/p", "b"),
        ];
        let failure = receive_judgments(
            &schema(),
            &changed,
            doc(TEXT).hash(),
            requested(),
            &received_judgments,
            JudgedBy::Ai,
        )
        .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::HashMismatch);
    }
}
