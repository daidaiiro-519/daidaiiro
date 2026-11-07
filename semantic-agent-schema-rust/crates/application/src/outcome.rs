//! 検証（validate）と意味的な検証（judge）の結果。events の validated と judged が持つ。
//! 判定の並びは、描画用の Vec に写さず、持っている組と判定から借りた行をイテレータで出す。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    ContentHash, Judgment, Path, RulePair, Subject, Verdict, Violation,
};
use serde_json::{Value, json};

use crate::commands::Invocation;
use crate::event::Counts;

/// 判定が無い組の理由。event.schema.json の judgment の `reason` に入れる。
const NOT_JUDGED_REASON: &str = "意味的な検証で、まだ判定していない";

/// AI への直し方の文と、次に実行するコマンド行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guidance {
    pub instruction: String,
    pub next: String,
}

/// 判定の 1 行。持っている組と判定から借りる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JudgmentLine<'a> {
    pub rule: &'a str,
    pub instance_location: &'a str,
    pub verdict: &'a str,
    pub by: &'a str,
    pub reason: &'a str,
}

impl JudgmentLine<'_> {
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
pub struct Outcome {
    /// 操作の通し番号。
    pub id: u64,
    pub path: Path,
    /// 文書の `$schema`。
    pub schema_id: String,
    /// 検証した時点の内容のハッシュ。
    pub content_hash: ContentHash,
    pub counts: Counts,
    /// 機械的な検証の違反。
    pub machine: Vec<Violation>,
    /// 判定が在る組。組の並びは、適用される組の並び。
    pub judged: Vec<(RulePair, Judgment)>,
    /// 判定が無い組。
    pub unjudged: Vec<RulePair>,
    /// 違反か未判定があるときの、次にすること。
    pub guidance: Option<Guidance>,
}

impl Outcome {
    /// 判定の並び。機械的な違反、判定が在る組、判定が無い組の順に、借りた行を 1 件ずつ返す。
    pub fn judgments(&self) -> impl Iterator<Item = JudgmentLine<'_>> {
        let machine = self.machine.iter().map(|violation| JudgmentLine {
            rule: violation.keyword_location(),
            instance_location: violation.instance_location().as_str(),
            verdict: Verdict::Violated.as_str(),
            by: "machine",
            reason: violation.message(),
        });
        let judged = self.judged.iter().map(|(pair, judgment)| JudgmentLine {
            rule: pair.rule_id(),
            instance_location: pair.instance_location().as_str(),
            verdict: judgment.verdict().as_str(),
            by: judgment.by().as_str(),
            reason: judgment.reason(),
        });
        let unjudged = self.unjudged.iter().map(|pair| JudgmentLine {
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
            "id": self.id,
            "path": self.path.as_str(),
            "schemaId": self.schema_id,
            "contentHash": self.content_hash.as_str(),
            "counts": self.counts.to_json(),
            "judgments": self.judgments().map(JudgmentLine::to_json).collect::<Vec<Value>>(),
        });
        if let (Some(guidance), Some(map)) = (&self.guidance, object.as_object_mut()) {
            map.insert("instruction".to_owned(), json!(guidance.instruction));
            map.insert("next".to_owned(), json!(guidance.next));
        }
        object
    }
}

/// 結果を組み立てる。`entries` は適用される組と対象、`found` は記録から引いた判定（対象で引いたもの）。
/// 判定が在る組は `judged` に、無い組は `unjudged` に分ける。件数は、そこから求める。
pub(crate) fn outcome(
    identity: Identity,
    violations: Vec<Violation>,
    entries: &[(RulePair, Subject)],
    mut found: HashMap<Subject, Judgment>,
    invocation: &Invocation,
) -> Outcome {
    let mut judged: Vec<(RulePair, Judgment)> = Vec::new();
    let mut unjudged: Vec<RulePair> = Vec::new();
    for (pair, subject) in entries {
        match found.remove(subject) {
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
    let counts = Counts {
        verified: counted(Verdict::Verified),
        violated: counted(Verdict::Violated) + violations.len() as u64,
        unverified: counted(Verdict::Unverified),
        not_judged: unjudged.len() as u64,
    };
    let mut result = Outcome {
        id: identity.id,
        path: identity.path,
        schema_id: identity.schema_id,
        content_hash: identity.content_hash,
        counts,
        machine: violations,
        judged,
        unjudged,
        guidance: None,
    };
    result.guidance = guidance(&result, invocation);
    result
}

/// 結果の持ち主を指す値。
pub(crate) struct Identity {
    pub id: u64,
    pub path: Path,
    pub schema_id: String,
    pub content_hash: ContentHash,
}

/// 次にすること。機械的な違反があれば JSON Patch で直す update、AI の違反だけなら更新の prompt の依頼、
/// 違反が無く未判定があれば意味的な検証の依頼。どれも無ければ無い。
fn guidance(outcome: &Outcome, invocation: &Invocation) -> Option<Guidance> {
    let path = outcome.path.as_str();
    let violated: Vec<String> = outcome
        .judgments()
        .filter(|line| line.verdict == Verdict::Violated.as_str())
        .map(|line| format!("rule {} の {:?}", line.rule, line.instance_location))
        .collect();
    if !outcome.machine.is_empty() {
        return Some(Guidance {
            instruction: format!(
                "{path} に violated の judgment がある（{}）。judgments の reason を見て、その instance location を直す JSON Patch を作り、next の update を実行する",
                violated.join("、")
            ),
            next: invocation.update_violated(path),
        });
    }
    if !violated.is_empty() {
        return Some(Guidance {
            instruction: format!(
                "{path} に、AI の判定で violated の judgment がある（{}）。judgments の reason を見て、同じ x-prompt の prompt に従って直すため、更新の prompt を依頼する",
                violated.join("、")
            ),
            next: invocation.semantic_update(path),
        });
    }
    if !outcome.unjudged.is_empty() {
        return Some(Guidance {
            instruction: format!(
                "{path} に、まだ判定していない rule と instance location の組が {} 件ある。意味的な検証で、判定の prompt を依頼する",
                outcome.unjudged.len()
            ),
            next: invocation.semantic_validate(path),
        });
    }
    None
}
