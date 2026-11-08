//! 検証（validate）と意味的な検証（semantic_validate）の結果。events の validated と judged が持つ。
//! 判定の並びは、描画用の Vec に写さず、持っている組と判定から借りた行をイテレータで出す。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    ContentHash, Judgment, JudgmentTarget, Path, RulePair, Verdict, Violation,
};
use serde_json::{Value, json};

use crate::events::event::VerdictCounts;
use crate::events::next_commands::NextCommands;

/// 判定が無い組の理由。event.schema.json の judgment の `reason` に入れる。
const NOT_JUDGED_REASON: &str = "意味的な検証で、まだ判定していない";

/// 判定の prompt が続くときに、先のイベントの instruction へ置く 1 文。
pub(crate) const FOLLOWED_BY_JUDGMENT_REQUEST: &str =
    "続けて judgment_requested が出る。その next を実行する";

/// violated があるイベントの instruction に置く 1 文。
const EXIT_CODE_NOTE: &str = "終了コード 1 は、violated があることを示す。エラーではない";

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

impl ReportedJudgment<'_> {
    pub(crate) fn to_json(self) -> Value {
        json!({
            "rule": self.rule,
            "instanceLocation": self.instance_location,
            "verdict": self.verdict,
            "by": self.by,
            "reason": self.reason,
        })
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
        let unjudged = self.unjudged_pairs.iter().map(|pair| ReportedJudgment {
            rule: pair.rule_id(),
            instance_location: pair.instance_location().as_str(),
            verdict: "not-judged",
            by: "ai",
            reason: NOT_JUDGED_REASON,
        });
        machine.chain(judged).chain(unjudged)
    }

    /// event.schema.json の validated と judged に通る JSON の値にする。
    pub(crate) fn to_json(&self, event: &str) -> Value {
        let mut object = json!({
            "event": event,
            "id": self.sequence,
            "path": self.path.as_str(),
            "schemaId": self.schema_id,
            "contentHash": self.content_hash.as_str(),
            "counts": self.counts.to_json(),
            "judgments": self.judgments().map(ReportedJudgment::to_json).collect::<Vec<Value>>(),
        });
        if let (Some(next_action), Some(map)) = (&self.next_action, object.as_object_mut()) {
            map.insert("instruction".to_owned(), json!(next_action.instruction));
            if let Some(next) = &next_action.next {
                map.insert("next".to_owned(), json!(next));
            }
        }
        object
    }
}

impl ValidationReport {
    /// 判定の prompt が続くとき、未判定だけの案内から next を外す。続く prompt が同じ操作を指すので、二重にしない。
    /// 違反があるときの案内は、判定の prompt と別の操作を指すので変えない。
    pub(crate) fn followed_by_judgment_request(&mut self) {
        if self.counts.violated == 0 && !self.unjudged_pairs.is_empty() {
            self.next_action = Some(NextAction {
                instruction: format!(
                    "{} に、まだ判定していない組が {} 件ある。{FOLLOWED_BY_JUDGMENT_REQUEST}",
                    self.path,
                    self.unjudged_pairs.len()
                ),
                next: None,
            });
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
