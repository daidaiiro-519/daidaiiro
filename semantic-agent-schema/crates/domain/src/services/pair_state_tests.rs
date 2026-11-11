//! 判定の組の状態遷移の試験。状態は、未判定 ・ 満たす ・ 違反 ・ 決められない の 4 つで、
//! verdict の not-judged ・ verified ・ violated ・ unverified に当たる。
//! 状態は組に持たせず、組（いまの評価）と判定（記録）から、網羅を求める（`require_coverage`）ときに導く。
//! 有効な遷移は表で、無効な遷移は 1 試験に 1 つで確かめる。

use std::collections::HashMap;

use crate::aggregates::document::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::services::coverage::require_coverage;
use crate::services::receive_judgment::{ReceivedJudgment, receive_judgments};
use crate::support::test_support::{concrete, rule};
use crate::values::concrete::{Concrete, RulePair};
use crate::values::hash::ContentHash;
use crate::values::judgment::{JudgedBy, Judgment, Verdict};
use crate::values::judgment_target::{JudgmentTarget, judgment_targets};
use crate::values::path::Path;
use crate::values::pointer::Pointer;

const ID: &str = "urn:test:c:v1";
const TEXT: &str = r#"{"p":"x"}"#;

/// 組の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// 組はあるが、判定が無い。
    Unjudged,
    Judged(Verdict),
}

fn schema() -> Concrete {
    Concrete::new(&concrete(ID, vec![], vec![rule("r", &[], &[])]), &[]).unwrap()
}

fn document(text: &str) -> Document {
    Document::new(Path::new("a.json").unwrap(), text.as_bytes().to_vec())
}

fn pair() -> RulePair {
    RulePair::new("r".to_owned(), Pointer::new("/p").unwrap())
}

fn entries(text: &str) -> Vec<(RulePair, JudgmentTarget)> {
    judgment_targets(&schema(), &document(text), vec![pair()]).unwrap()
}

/// 記録の代わりに、判定を対象で引く表。同じ対象は、後に足した判定が勝つ。
fn recorded(judgments: &[Judgment]) -> HashMap<JudgmentTarget, Judgment> {
    judgments
        .iter()
        .map(|judgment| (judgment.target().clone(), judgment.clone()))
        .collect()
}

/// いまの文書（`text`）での組の状態。
fn state_in(text: &str, judgments: &[Judgment]) -> State {
    let store = recorded(judgments);
    let coverage = require_coverage(&entries(text), |target| store.get(target));
    match coverage.unjudged_count() {
        0 => State::Judged(store[&entries(text)[0].1].verdict()),
        _ => State::Unjudged,
    }
}

fn received(verdict: Verdict, reason: &str) -> ReceivedJudgment {
    ReceivedJudgment {
        rule_id: "r".to_owned(),
        instance_location: Pointer::new("/p").unwrap(),
        verdict,
        reason: reason.to_owned(),
    }
}

/// 判定を受け取る。
fn receive(text: &str, verdict: Verdict, reason: &str) -> Result<Vec<Judgment>, Failure> {
    let doc = document(text);
    receive_judgments(
        &schema(),
        &doc,
        &doc.hash().clone(),
        vec![pair()],
        &[received(verdict, reason)],
        JudgedBy::Ai,
    )
}

/// 受け取った判定を、あとに足したものとして記録に重ねた判定の並び。
fn after(first: Verdict, second: Verdict) -> Vec<Judgment> {
    let mut judgments = receive(TEXT, first, "一").unwrap();
    judgments.extend(receive(TEXT, second, "二").unwrap());
    judgments
}

#[test]
fn まだ無い組は_変更点が出て_rule_が当たると_未判定になる() {
    assert_eq!(state_in(TEXT, &[]), State::Unjudged);
}

#[test]
fn 未判定は_判定の理由つきの結果で_満たす_違反_決められないのどれかになる() {
    let reached: Vec<State> = [Verdict::Verified, Verdict::Violated, Verdict::Unverified]
        .into_iter()
        .map(|verdict| state_in(TEXT, &receive(TEXT, verdict, "理由").unwrap()))
        .collect();
    assert_eq!(
        reached,
        [
            State::Judged(Verdict::Verified),
            State::Judged(Verdict::Violated),
            State::Judged(Verdict::Unverified)
        ]
    );
}

#[test]
fn 判定済みは_判定し直すと_満たす_違反_決められないのどれにもなる() {
    let all = [Verdict::Verified, Verdict::Violated, Verdict::Unverified];
    let mismatched: Vec<(Verdict, Verdict)> = all
        .into_iter()
        .flat_map(|first| all.into_iter().map(move |second| (first, second)))
        .filter(|(first, second)| state_in(TEXT, &after(*first, *second)) != State::Judged(*second))
        .collect();
    assert_eq!(mismatched, vec![]);
}

#[test]
fn 判定済みは_組の値が変わると_未判定に戻る() {
    let judgments = receive(TEXT, Verdict::Verified, "理由").unwrap();
    assert_eq!(state_in(r#"{"p":"changed"}"#, &judgments), State::Unjudged);
}

#[test]
fn 判定済みは_値が変わらなければ_未判定に戻らない() {
    let judgments = receive(TEXT, Verdict::Violated, "理由").unwrap();
    assert_eq!(
        state_in(r#"{ "p" : "x" }"#, &judgments),
        State::Judged(Verdict::Violated)
    );
}

#[test]
fn 理由の無い結果では_未判定は判定済みにならない() {
    let failure = receive(TEXT, Verdict::Verified, "").unwrap_err();
    assert_eq!(
        (failure.code(), state_in(TEXT, &[])),
        (ErrorCode::ResponseMismatch, State::Unjudged)
    );
}

#[test]
fn 内容のハッシュが違う結果では_未判定は判定済みにならない() {
    let doc = document(TEXT);
    let failure = receive_judgments(
        &schema(),
        &doc,
        &ContentHash::of(b"other"),
        vec![pair()],
        &[received(Verdict::Verified, "理由")],
        JudgedBy::Ai,
    )
    .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::HashMismatch);
}

#[test]
fn まだ無い組への結果では_判定済みにならない() {
    let doc = document(TEXT);
    let elsewhere = ReceivedJudgment {
        rule_id: "r".to_owned(),
        instance_location: Pointer::new("/none").unwrap(),
        verdict: Verdict::Verified,
        reason: "理由".to_owned(),
    };
    let failure = receive_judgments(
        &schema(),
        &doc,
        &doc.hash().clone(),
        vec![pair()],
        &[elsewhere],
        JudgedBy::Ai,
    )
    .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::ResponseMismatch);
}

#[test]
fn 違反の判定も_判定が在る組に数え_違反の件数に数える() {
    let violated = receive(TEXT, Verdict::Violated, "理由").unwrap();
    let store = recorded(&violated);
    let coverage = require_coverage(&entries(TEXT), |target| store.get(target));
    assert_eq!((coverage.judged_count(), coverage.violated_count()), (1, 1));
}
