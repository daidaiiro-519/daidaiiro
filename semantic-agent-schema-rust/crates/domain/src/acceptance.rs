use std::collections::{HashMap, HashSet};

use crate::concrete::{Concrete, RulePair};
use crate::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::hash::ContentHash;
use crate::judgment::{By, Judgment, Verdict};
use crate::pointer::Pointer;
use crate::subject::subjects;

/// 受け取った判定 1 件。AI の response の judgments の 1 要素に当たる。
/// 受動的なデータなので、フィールドは公開する。照合は `accept` が行う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// 判定した rule の id。
    pub rule: String,
    /// 判定した値の位置。
    pub instance_location: Pointer,
    pub verdict: Verdict,
    pub reason: String,
}

/// 判定を受け取る。受け取りの決まりを 1 か所に置く。
///
/// 1. `expected`（prompt が写した文書のハッシュ）が、いまの文書のハッシュと同じ。違えば `hash_mismatch`。
/// 2. `answers` が、求めた組（`requested`）と過不足なく一致する。重なる答えも過とする。違えば `response_mismatch`。
/// 3. reason が空でない。空なら `response_mismatch`。
///
/// 通れば、組と同じ並びで、対象つきの判定を返す。判定は対象で識別するので、同じ判定を追記しても害がない。
pub fn accept(
    concrete: &Concrete,
    document: &Document,
    expected: &ContentHash,
    requested: Vec<RulePair>,
    answers: &[Answer],
    by: By,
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
    let mut by_pair: HashMap<RulePair, &Answer> = HashMap::with_capacity(answers.len());
    let mut excess: Vec<String> = Vec::new();
    for answer in answers {
        let pair = RulePair::new(answer.rule.clone(), answer.instance_location.clone());
        let requested_pair = requested.contains(&pair);
        if !requested_pair || by_pair.insert(pair, answer).is_some() {
            excess.push(describe(&answer.rule, &answer.instance_location));
        }
    }
    let answered: HashSet<&RulePair> = by_pair.keys().collect();
    let missing: Vec<String> = requested
        .iter()
        .filter(|pair| !answered.contains(pair))
        .map(|pair| describe(pair.rule_id(), pair.instance_location()))
        .collect();
    if !excess.is_empty() || !missing.is_empty() {
        return Err(Failure::new(
            ErrorCode::ResponseMismatch,
            document.path().as_str(),
            format!(
                "response が求めた組と合わない（prompt に無い、または重なる組 {excess:?}、答えが無い組 {missing:?}）"
            ),
            "prompt をもう一度読み、求められた組だけに答える response を作って、同じコマンドをもう一度実行する",
        ));
    }
    subjects(concrete, document, requested)?
        .into_iter()
        .filter_map(|(pair, subject)| {
            by_pair.get(&pair).map(|answer| {
                Judgment::new(subject, answer.verdict, by, &answer.reason).map_err(|failure| {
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
    use crate::path::Path;
    use crate::test_support::{concrete, rule};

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

    fn answer(rule_id: &str, location: &str, reason: &str) -> Answer {
        Answer {
            rule: rule_id.to_owned(),
            instance_location: Pointer::new(location).unwrap(),
            verdict: Verdict::Verified,
            reason: reason.to_owned(),
        }
    }

    fn requested() -> Vec<RulePair> {
        vec![pair("r1", "/p"), pair("r2", "/p")]
    }

    fn run(expected: &ContentHash, answers: &[Answer]) -> Result<Vec<Judgment>, Failure> {
        accept(
            &schema(),
            &doc(TEXT),
            expected,
            requested(),
            answers,
            By::Ai,
        )
    }

    #[test]
    fn 過不足のない答えは_対象つきの判定になる() {
        let document = doc(TEXT);
        let answers = [answer("r2", "/p", "二"), answer("r1", "/p", "一")];
        let judgments = run(document.hash(), &answers).unwrap();
        let reasons: Vec<&str> = judgments.iter().map(Judgment::reason).collect();
        assert_eq!(reasons, ["一", "二"]);
        assert_eq!(judgments[0].by(), By::Ai);
        let made = subjects(&schema(), &document, requested()).unwrap();
        assert_eq!(judgments[0].subject(), &made[0].1);
        assert_eq!(judgments[1].subject(), &made[1].1);
    }

    #[test]
    fn 文書のハッシュが違えば_hash_mismatch() {
        let stale = ContentHash::of(b"{}");
        let failure = run(&stale, &[answer("r1", "/p", "a"), answer("r2", "/p", "b")]).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::HashMismatch);
        assert_eq!(failure.path(), "a.json");
        assert!(!failure.next_action().is_empty());
    }

    /// 表の 1 行。説明 ・ 答え。
    type Case = (&'static str, Vec<Answer>);

    fn rejected_with_wrong_code(cases: &[Case]) -> Vec<&'static str> {
        let hash = doc(TEXT).hash().clone();
        cases
            .iter()
            .filter(|(_, answers)| {
                run(&hash, answers).err().map(|f| f.code()) != Some(ErrorCode::ResponseMismatch)
            })
            .map(|(name, _)| *name)
            .collect()
    }

    #[test]
    fn 求めた組と合わない答えの表() {
        let cases: Vec<Case> = vec![
            ("答えが 1 件足りない", vec![answer("r1", "/p", "a")]),
            ("答えが無い", vec![]),
            (
                "prompt に無い位置",
                vec![
                    answer("r1", "/p", "a"),
                    answer("r2", "/p", "b"),
                    answer("r2", "/q", "c"),
                ],
            ),
            (
                "prompt に無い rule",
                vec![answer("r1", "/p", "a"), answer("zz", "/p", "b")],
            ),
            (
                "同じ組に 2 回答える",
                vec![
                    answer("r1", "/p", "a"),
                    answer("r1", "/p", "b"),
                    answer("r2", "/p", "c"),
                ],
            ),
            (
                "reason が空",
                vec![answer("r1", "/p", ""), answer("r2", "/p", "b")],
            ),
        ];
        assert_eq!(rejected_with_wrong_code(&cases), Vec::<&str>::new());
    }

    #[test]
    fn 文書が変わっていれば_答えが正しくても_受け取らない() {
        let changed = doc(r#"{"p":"y","start":1}"#);
        let answers = [answer("r1", "/p", "a"), answer("r2", "/p", "b")];
        let failure = accept(
            &schema(),
            &changed,
            doc(TEXT).hash(),
            requested(),
            &answers,
            By::Ai,
        )
        .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::HashMismatch);
    }
}
