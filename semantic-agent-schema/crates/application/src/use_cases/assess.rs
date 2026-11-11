//! 書いた文書の網羅の状況。適用される組を、いまの評価から作り、記録の判定と対象で照らす。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    Concrete, ContentHash, Document, Failure, Judgment, JudgmentTarget, RulePair, Verdict,
    Violation, convention, judgment_targets, require_coverage,
};

use crate::events::event::{Event, VerdictCounts};
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{Loaded, judgment_text};
use crate::ports::{PromptTexts, Records, Schemas, Validator};
use crate::use_cases::subschema::PromptSubschema;

/// 文書の機械的な違反。スキーマの検査の違反に、具体スキーマ（Abstract に従う文書）の作法の違反を足す。
/// 作法の違反は、rule `convention` の違反として返る。
pub fn machine_violations<V: Validator>(
    validator: &V,
    schema_id: &str,
    document: &Document,
) -> Result<Vec<Violation>, Failure> {
    let mut violations = validator.check(schema_id, document)?;
    violations.extend(convention::violations(document, &[])?);
    Ok(violations)
}

/// 網羅の状況。
pub(crate) struct Assessment {
    pub counts: VerdictCounts,
    /// 文書が従うスキーマのハッシュ。Concrete なら Concrete のハッシュ（参照先の定義を含む）、
    /// rule を持たないスキーマなら、そのスキーマの内容のハッシュ。
    pub concrete_hash: ContentHash,
    /// 判定が無い組。判定を求める組である。
    pub unjudged: Vec<RulePair>,
    pub subschemas: Vec<PromptSubschema>,
    /// 適用される組と、その対象。具体スキーマでなければ空。
    pub entries: Vec<(RulePair, JudgmentTarget)>,
    /// 組の対象に合う、記録の判定。
    pub found: HashMap<JudgmentTarget, Judgment>,
    /// 判定を受け取る照合に使う具体スキーマ。具体スキーマでなければ `None`。
    pub concrete: Option<Concrete>,
}

/// `document` が従う具体スキーマ `schema_id` について、網羅の状況を求める。
/// rule を持たないスキーマ（通常の JSON のスキーマなど）に従う文書は、組が無い。
/// 具体スキーマ自身（Abstract に従う文書）は、Abstract の rule で判定する組を持つ。
pub(crate) fn assess<V: Validator, S: Schemas, R: Records>(
    validator: &V,
    schemas: &S,
    records: &R,
    document: &Document,
    schema_id: &str,
) -> Result<Assessment, Failure> {
    let loaded = Loaded::load(schemas, schema_id)?;
    let subschemas = loaded.subschemas();
    if !Concrete::judges_documents(loaded.root()) {
        return Ok(Assessment {
            concrete_hash: ContentHash::of(loaded.root().to_string().as_bytes()),
            counts: VerdictCounts {
                verified: 0,
                violated: 0,
                unverified: 0,
                unjudged: 0,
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
    let entries = judgment_targets(&concrete, document, concrete.pairs(&prompt_pairs))?;
    let targets: Vec<&JudgmentTarget> = entries.iter().map(|(_, target)| target).collect();
    let mut found: HashMap<JudgmentTarget, Judgment> = HashMap::new();
    for (index, judgment) in records.find_judgments(&targets)? {
        found.insert(targets[index].clone(), judgment);
    }
    let state = require_coverage(&entries, |target| found.get(target));
    let counted = |verdict: Verdict| {
        found
            .values()
            .filter(|judgment| judgment.verdict() == verdict)
            .count() as u64
    };
    Ok(Assessment {
        concrete_hash: concrete.digest().clone(),
        counts: VerdictCounts {
            verified: counted(Verdict::Verified),
            violated: counted(Verdict::Violated),
            unverified: counted(Verdict::Unverified),
            unjudged: state.unjudged_count() as u64,
        },
        unjudged: state.unjudged_pairs().to_vec(),
        subschemas,
        entries,
        found,
        concrete: Some(concrete),
    })
}

/// 判定を求める組があれば、判定の prompt を持つイベントを返す。
pub(crate) fn judgment_event<T: PromptTexts>(
    texts: &T,
    document: &Document,
    assessment: &Assessment,
    next_commands: &NextCommands,
) -> Result<Option<Event>, Failure> {
    judgment_request(
        texts,
        document,
        &assessment.subschemas,
        &assessment.unjudged,
        assessment
            .entries
            .len()
            .saturating_sub(assessment.unjudged.len()),
        assessment.counts,
        next_commands,
    )
}

/// `unjudged` の組があれば、判定の prompt を持つイベントを返す。`carried` は記録の判定を引き継いでいる組の数、`counts` はイベントに載せる件数。
pub(crate) fn judgment_request<T: PromptTexts>(
    texts: &T,
    document: &Document,
    subschemas: &[PromptSubschema],
    unjudged: &[RulePair],
    carried: usize,
    counts: VerdictCounts,
    next_commands: &NextCommands,
) -> Result<Option<Event>, Failure> {
    if unjudged.is_empty() {
        return Ok(None);
    }
    let text = judgment_text(
        texts,
        document.path(),
        document.hash(),
        subschemas,
        unjudged,
        carried,
        next_commands,
    )?;
    Ok(Some(Event::JudgmentRequested { text, counts }))
}
