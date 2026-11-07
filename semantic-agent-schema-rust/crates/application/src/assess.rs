//! 書いた文書の網羅の状況。適用される組を、いまの評価から作り、記録の判定と対象で照らす。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    Concrete, Document, Failure, Judgment, RulePair, Subject, Verdict, coverage, subjects,
};

use crate::commands::Invocation;
use crate::event::{Counts, Event};
use crate::ports::{Records, Schemas, Validator};
use crate::prompt::{Loaded, judgment_prompt};
use crate::subschema::Subschema;

/// 網羅の状況。
pub(crate) struct Assessment {
    pub counts: Counts,
    /// 判定が無い組。判定を求める組である。
    pub unjudged: Vec<RulePair>,
    pub subschemas: Vec<Subschema>,
    /// 適用される組と、その対象。具体スキーマでなければ空。
    pub entries: Vec<(RulePair, Subject)>,
    /// 組の対象に合う、記録の判定。
    pub found: HashMap<Subject, Judgment>,
    /// 判定を受け取る照合に使う具体スキーマ。具体スキーマでなければ `None`。
    pub concrete: Option<Concrete>,
}

/// `document` が従う具体スキーマ `schema_id` について、網羅の状況を求める。
/// 具体スキーマでないスキーマに従う文書（具体スキーマ自身など）は、組が無い。
pub(crate) fn assess<V: Validator, S: Schemas, R: Records>(
    validator: &V,
    schemas: &S,
    records: &R,
    document: &Document,
    schema_id: &str,
) -> Result<Assessment, Failure> {
    let loaded = Loaded::load(schemas, schema_id)?;
    let subschemas = loaded.subschemas();
    if !Concrete::is_concrete(loaded.root()) {
        return Ok(Assessment {
            counts: Counts {
                verified: 0,
                violated: 0,
                unverified: 0,
                not_judged: 0,
            },
            unjudged: Vec::new(),
            subschemas,
            entries: Vec::new(),
            found: HashMap::new(),
            concrete: None,
        });
    }
    let concrete = Concrete::new(loaded.root(), &loaded.definitions)?;
    let prompt_pairs = validator.evaluate(schema_id, document)?;
    let entries = subjects(&concrete, document, concrete.pairs(&prompt_pairs))?;
    let mut found: HashMap<Subject, Judgment> = HashMap::new();
    for (_, subject) in &entries {
        if let Some(judgment) = records.find(subject)? {
            found.insert(subject.clone(), judgment);
        }
    }
    let state = coverage(&entries, |subject| found.get(subject));
    let counted = |verdict: Verdict| {
        found
            .values()
            .filter(|judgment| judgment.verdict() == verdict)
            .count() as u64
    };
    Ok(Assessment {
        counts: Counts {
            verified: counted(Verdict::Verified),
            violated: counted(Verdict::Violated),
            unverified: counted(Verdict::Unverified),
            not_judged: state.unjudged() as u64,
        },
        unjudged: state.unjudged_pairs().to_vec(),
        subschemas,
        entries,
        found,
        concrete: Some(concrete),
    })
}

/// 判定を求める組があれば、判定の prompt を持つイベントを返す。
pub(crate) fn judgment_event<S: Schemas>(
    schemas: &S,
    document: &Document,
    assessment: &Assessment,
    invocation: &Invocation,
) -> Result<Option<Event>, Failure> {
    judgment_request(
        schemas,
        document,
        &assessment.subschemas,
        &assessment.unjudged,
        assessment.counts,
        invocation,
    )
}

/// `unjudged` の組があれば、判定の prompt を持つイベントを返す。`counts` はイベントに載せる件数。
pub(crate) fn judgment_request<S: Schemas>(
    schemas: &S,
    document: &Document,
    subschemas: &[Subschema],
    unjudged: &[RulePair],
    counts: Counts,
    invocation: &Invocation,
) -> Result<Option<Event>, Failure> {
    if unjudged.is_empty() {
        return Ok(None);
    }
    let prompt = judgment_prompt(
        schemas,
        document.path(),
        document.hash(),
        subschemas,
        unjudged,
        invocation,
    )?;
    Ok(Some(Event::JudgmentRequested { prompt, counts }))
}
