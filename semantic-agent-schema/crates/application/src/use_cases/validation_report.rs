//! 検証（validate）と意味的な検証（semantic_validate）の結果。events の validated と judged が持つ。
//! 判定の並びは、描画用の Vec に写さず、持っている組と判定から借りた行をイテレータで出す。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    ContentHash, Judgment, JudgmentTarget, Path, RulePair, Verdict, Violation,
};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::Value;

use crate::events::event::VerdictCounts;
use crate::events::next_commands::NextCommands;

/// 判定が無い組の理由。event.schema.json の judgment の `reason` に入れる。
const NOT_JUDGED_REASON: &str = "意味的な検証で、まだ判定していない";

/// 判定の prompt が続くときに、先のイベントの instruction へ置く 1 文。
pub(crate) const FOLLOWED_BY_JUDGMENT_REQUEST: &str =
    "続けて judgment_requested が出る。その next を実行する";

/// violated があるイベントの instruction に置く 1 文。
const EXIT_CODE_NOTE: &str = "終了コード 1 は、violated があることを示す。エラーではない";

/// 結果の報告の種類。events の validated と judged。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    /// 検証。判定が無い組（not-judged）は、件数（counts）と続く judgment_requested が持つので、judgments に出さない。
    Validated,
    /// 判定の記録。判定が無い組も judgments に出す。
    Judged,
}

impl ReportKind {
    fn as_str(self) -> &'static str {
        match self {
            ReportKind::Validated => "validated",
            ReportKind::Judged => "judged",
        }
    }
}

/// AI への直し方の文と、次に実行するコマンド行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextAction {
    pub instruction: String,
    /// 判定の prompt が続くときの未判定の案内は、続く prompt が次にすることを持つので無い。
    pub next: Option<String>,
}

/// 判定の 1 行。持っている組と判定から借りる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedJudgment<'a> {
    pub rule: &'a str,
    pub instance_location: &'a str,
    pub verdict: &'a str,
    pub by: &'a str,
    pub reason: &'a str,
}

/// キーは名前の順に並べる。
impl Serialize for ReportedJudgment<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(5))?;
        map.serialize_entry("by", self.by)?;
        map.serialize_entry("instanceLocation", self.instance_location)?;
        map.serialize_entry("reason", self.reason)?;
        map.serialize_entry("rule", self.rule)?;
        map.serialize_entry("verdict", self.verdict)?;
        map.end()
    }
}

/// 検証または意味的な検証の結果。件数は組と判定から求めた値で、記録には保存しない。
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationReport {
    /// 操作の通し番号。
    pub sequence: u64,
    pub path: Path,
    /// 文書の `$schema`。
    pub schema_id: String,
    /// 検証した時点の内容のハッシュ。
    pub content_hash: ContentHash,
    pub counts: VerdictCounts,
    /// 機械的な検証の違反。
    pub violations: Vec<Violation>,
    /// 判定が在る組。組の並びは、適用される組の並び。
    pub judged_pairs: Vec<(RulePair, Judgment)>,
    /// 判定が無い組。
    pub unjudged_pairs: Vec<RulePair>,
    /// 違反か未判定があるときの、次にすること。
    pub next_action: Option<NextAction>,
}

impl ValidationReport {
    /// 判定の並び。機械的な違反、判定が在る組、判定が無い組の順に、借りた行を 1 件ずつ返す。
    pub fn judgments(&self) -> impl Iterator<Item = ReportedJudgment<'_>> {
        self.judgments_with(true)
    }

    /// `with_unjudged` が false なら、判定が無い組（not-judged）を除く。
    fn judgments_with(&self, with_unjudged: bool) -> impl Iterator<Item = ReportedJudgment<'_>> {
        let machine = self.violations.iter().map(|violation| ReportedJudgment {
            rule: violation.keyword_location(),
            instance_location: violation.instance_location().as_str(),
            verdict: Verdict::Violated.as_str(),
            by: "machine",
            reason: violation.message(),
        });
        let judged = self
            .judged_pairs
            .iter()
            .map(|(pair, judgment)| ReportedJudgment {
                rule: pair.rule_id(),
                instance_location: pair.instance_location().as_str(),
                verdict: judgment.verdict().as_str(),
                by: judgment.by().as_str(),
                reason: judgment.reason(),
            });
        let unjudged = self.unjudged_pairs.iter().filter(move |_| with_unjudged);
        let unjudged = unjudged.map(|pair| ReportedJudgment {
            rule: pair.rule_id(),
            instance_location: pair.instance_location().as_str(),
            verdict: "not-judged",
            by: "ai",
            reason: NOT_JUDGED_REASON,
        });
        machine.chain(judged).chain(unjudged)
    }

    /// event.schema.json の validated と judged に通る JSON の値にする。
    pub(crate) fn to_json(&self, kind: ReportKind) -> Value {
        // 値の木を作る道具として、書き出しと同じ `Serialize` を使う。
        serde_json::to_value(self.as_event(kind)).unwrap_or(Value::Null)
    }

    /// 書き出し用の借りた形。判定の一覧を値の木にせず、そのまま書き出せる。
    pub fn as_event(&self, kind: ReportKind) -> ReportEvent<'_> {
        ReportEvent { report: self, kind }
    }
}

/// イベント validated と judged を、値の木にせず書き出すための形。キーは名前の順に並べる。
pub struct ReportEvent<'a> {
    report: &'a ValidationReport,
    kind: ReportKind,
}

/// 判定の一覧を、持っている組と判定から借りた行のイテレータで書く。bool は、判定が無い組を含めるか。
struct Judgments<'a>(&'a ValidationReport, bool);

impl Serialize for Judgments<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.judgments_with(self.1))
    }
}

impl Serialize for ReportEvent<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let report = self.report;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("contentHash", report.content_hash.as_str())?;
        map.serialize_entry("counts", &report.counts)?;
        map.serialize_entry("event", self.kind.as_str())?;
        map.serialize_entry("id", &report.sequence)?;
        if let Some(next_action) = &report.next_action {
            map.serialize_entry("instruction", &next_action.instruction)?;
        }
        map.serialize_entry(
            "judgments",
            &Judgments(report, self.kind == ReportKind::Judged),
        )?;
        if let Some(next) = report.next_action.as_ref().and_then(|a| a.next.as_ref()) {
            map.serialize_entry("next", next)?;
        }
        map.serialize_entry("path", report.path.as_str())?;
        map.serialize_entry("schemaId", &report.schema_id)?;
        map.end()
    }
}

impl ValidationReport {
    /// 判定の prompt が続くとき、未判定だけの案内から next を外す。続く prompt が同じ操作を指すので、二重にしない。
    /// 違反があるときの案内は、判定の prompt と別の操作を指すので変えない。
    /// `concrete_first` は、先に Concrete の判定の依頼を返したときの Concrete の path。`change` は、Concrete が前回の
    /// 判定のあとに変わったことと、変えた操作を伝える文。どちらも、続く prompt の案内に書き足す。
    pub(crate) fn followed_by_judgment_request(
        &mut self,
        concrete_first: Option<&Path>,
        change: Option<&str>,
    ) {
        if self.counts.violated == 0 && !self.unjudged_pairs.is_empty() {
            let first = concrete_first.map_or_else(String::new, |concrete| {
                format!("先に、Concrete {concrete} の判定していない組を判定する。")
            });
            self.next_action = Some(NextAction {
                instruction: format!(
                    "{} に、まだ判定していない組が {} 件ある。{first}{FOLLOWED_BY_JUDGMENT_REQUEST}",
                    self.path,
                    self.unjudged_pairs.len()
                ),
                next: None,
            });
        }
        if let (Some(change), Some(action)) = (change, self.next_action.as_mut()) {
            action.instruction = format!("{}。{change}", action.instruction);
        }
    }
}

/// 結果を組み立てる。`entries` は適用される組と対象、`found` は記録から引いた判定（対象で引いたもの）。
/// 判定が在る組は `judged` に、無い組は `unjudged` に分ける。件数は、そこから求める。
pub(crate) fn build_report(
    identity: Identity,
    violations: Vec<Violation>,
    entries: &[(RulePair, JudgmentTarget)],
    mut found: HashMap<JudgmentTarget, Judgment>,
    next_commands: &NextCommands,
) -> ValidationReport {
    let mut judged: Vec<(RulePair, Judgment)> = Vec::new();
    let mut unjudged: Vec<RulePair> = Vec::new();
    for (pair, target) in entries {
        match found.remove(target) {
            Some(judgment) => judged.push((pair.clone(), judgment)),
            None => unjudged.push(pair.clone()),
        }
    }
    let counted = |verdict: Verdict| {
        judged
            .iter()
            .filter(|(_, judgment)| judgment.verdict() == verdict)
            .count() as u64
    };
    let counts = VerdictCounts {
        verified: counted(Verdict::Verified),
        violated: counted(Verdict::Violated) + violations.len() as u64,
        unverified: counted(Verdict::Unverified),
        unjudged: unjudged.len() as u64,
    };
    let mut result = ValidationReport {
        sequence: identity.sequence,
        path: identity.path,
        schema_id: identity.schema_id,
        content_hash: identity.content_hash,
        counts,
        violations,
        judged_pairs: judged,
        unjudged_pairs: unjudged,
        next_action: None,
    };
    result.next_action = next_action(&result, next_commands);
    result
}

/// 結果の持ち主を指す値。
pub(crate) struct Identity {
    pub sequence: u64,
    pub path: Path,
    pub schema_id: String,
    pub content_hash: ContentHash,
}

/// 次にすること。機械的な違反があれば JSON Patch で直す update、AI の違反だけなら更新の prompt の依頼、
/// 違反が無く未判定があれば意味的な検証の依頼。どれも無ければ無い。
fn next_action(report: &ValidationReport, next_commands: &NextCommands) -> Option<NextAction> {
    let path = report.path.as_str();
    if report.counts.violated > 0 {
        let has_machine = !report.violations.is_empty();
        return Some(if has_machine {
            NextAction {
                instruction: format!(
                    "{path} に violated がある。{EXIT_CODE_NOTE}。judgments の reason を見て、その instanceLocation を直す JSON Patch を作り、next の update を実行する"
                ),
                next: Some(next_commands.update_violated(path)),
            }
        } else if report.unjudged_pairs.is_empty() {
            NextAction {
                instruction: format!(
                    "{path} に violated がある。{EXIT_CODE_NOTE}。judgments の reason を見て、next を実行し、直す依頼を受け取る"
                ),
                next: Some(next_commands.semantic_update(path)),
            }
        } else {
            NextAction {
                instruction: format!(
                    "{path} に violated がある。{EXIT_CODE_NOTE}。まだ判定していない組が {} 件あるので、先に、続く judgment_requested の next で判定を記録する。そのあと judgments の reason を見て、ここの next を実行し、直す依頼を受け取る",
                    report.unjudged_pairs.len()
                ),
                next: Some(next_commands.semantic_update(path)),
            }
        });
    }
    if !report.unjudged_pairs.is_empty() {
        return Some(NextAction {
            instruction: format!(
                "{path} に、まだ判定していない rule と instance location の組が {} 件ある。意味的な検証で、判定の prompt を依頼する",
                report.unjudged_pairs.len()
            ),
            next: Some(next_commands.semantic_validate(path)),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use semantic_agent_schema_domain::{
        ContentHash, JudgedBy, Judgment, JudgmentTarget, Pointer, RulePair,
    };

    use super::*;

    fn report(next_action: Option<NextAction>) -> ValidationReport {
        let pointer = |text: &str| Pointer::new(text).unwrap();
        let target = JudgmentTarget::new(
            ContentHash::of(b"q"),
            "r1",
            Path::new("a.json").unwrap(),
            pointer("/a"),
            ContentHash::of(b"v"),
        );
        ValidationReport {
            sequence: 7,
            path: Path::new("a.json").unwrap(),
            schema_id: "urn:test:c:v1".to_owned(),
            content_hash: ContentHash::of(b"{}"),
            counts: VerdictCounts {
                verified: 1,
                violated: 2,
                unverified: 3,
                unjudged: 4,
            },
            violations: vec![Violation::new(
                pointer("/b"),
                "urn:test:c:v1#/properties/b".to_owned(),
                "\"引用\" と 改行\n".to_owned(),
            )],
            judged_pairs: vec![(
                RulePair::new("r1".to_owned(), pointer("/a")),
                Judgment::new(target, Verdict::Violated, JudgedBy::Ai, "理由 `x`").unwrap(),
            )],
            unjudged_pairs: vec![RulePair::new("r2".to_owned(), pointer("/c"))],
            next_action,
        }
    }

    #[test]
    fn 値の木を作らず書き出した文字列は_値の木を書き出した文字列と同じ() {
        let cases = [
            report(None),
            report(Some(NextAction {
                instruction: "直す".to_owned(),
                next: None,
            })),
            report(Some(NextAction {
                instruction: "直す".to_owned(),
                next: Some("semantic-agent-schema update a.json".to_owned()),
            })),
        ];
        let differing: Vec<usize> = cases
            .iter()
            .enumerate()
            .filter(|(_, report)| {
                let written =
                    serde_json::to_string(&report.as_event(ReportKind::Validated)).unwrap();
                written != serde_json::to_string(&report.to_json(ReportKind::Validated)).unwrap()
            })
            .map(|(index, _)| index)
            .collect();
        assert_eq!(differing, Vec::<usize>::new());
    }

    #[test]
    fn 書き出した判定の行は_判定の並びと同じ数で_機械の違反_判定が在る組_判定が無い組の順() {
        let report = report(None);
        let written: Value = serde_json::to_value(report.as_event(ReportKind::Judged)).unwrap();
        let verdicts: Vec<&str> = written["judgments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["verdict"].as_str().unwrap())
            .collect();
        assert_eq!(verdicts, ["violated", "violated", "not-judged"]);
        assert_eq!(written["event"], "judged");
    }

    #[test]
    fn validated_の_judgments_は_not_judged_を出さず_judged_は出す() {
        let report = report(None);
        let verdicts = |kind: ReportKind| -> Vec<String> {
            let written: Value = serde_json::to_value(report.as_event(kind)).unwrap();
            written["judgments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["verdict"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(
            (
                verdicts(ReportKind::Validated),
                verdicts(ReportKind::Judged)
            ),
            (
                vec!["violated".to_owned(), "violated".to_owned()],
                vec![
                    "violated".to_owned(),
                    "violated".to_owned(),
                    "not-judged".to_owned()
                ]
            )
        );
    }

    #[test]
    fn 判定が全部_not_judged_でも_validated_は空の_judgments_を残す() {
        let mut only_unjudged = report(None);
        only_unjudged.violations.clear();
        only_unjudged.judged_pairs.clear();
        let written: Value =
            serde_json::to_value(only_unjudged.as_event(ReportKind::Validated)).unwrap();
        assert_eq!(written["judgments"], serde_json::json!([]));
    }
}
