//! 書いた文書の網羅の状況。適用される組を、いまの評価から作り、記録の判定と対象で照らす。

use std::collections::HashMap;

use semantic_agent_schema_domain::{
    Change, Changes, Concrete, ContentHash, Document, Failure, Judgment, JudgmentTarget, Path,
    RulePair, Verdict, Violation, convention, judgment_targets, require_coverage,
};

use crate::events::event::{Event, VerdictCounts};
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{Loaded, judgment_text, schema_id_of};
use crate::ports::{Documents, PromptTexts, Records, Schemas, Validator};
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
    /// 判定が無い組。
    pub unjudged: Vec<RulePair>,
    /// 判定が無い組のうち、判定の依頼に入れる組。変更点に当たる組である（変更点は、直前の judge の内容と比べて求める）。
    pub requested: Vec<RulePair>,
    /// Concrete のハッシュが、直前の judge のときと違う。
    pub concrete_changed: bool,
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
            requested: Vec::new(),
            concrete_changed: false,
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
    let (requested, concrete_changed) = if state.unjudged_count() == 0 {
        (Vec::new(), false)
    } else {
        let baseline = records.last_judged(document.path())?;
        let changes = Changes::find(baseline.as_ref(), document, concrete.digest())?;
        document.release_json();
        let requested = changes.requested(baseline.as_ref(), &concrete, state.unjudged_pairs());
        let changed = baseline
            .as_ref()
            .is_some_and(|base| base.operation.concrete_hash != *concrete.digest());
        (requested, changed)
    };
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
        requested,
        concrete_changed,
        subschemas,
        entries,
        found,
        concrete: Some(concrete),
    })
}

/// 判定の依頼を返す。インスタンスに判定の依頼に入れる組があるときだけ返す。
/// `instance_counts` は、インスタンスの依頼に載せる件数。`fresh` は、いま書こうとしている change（記録にまだ無い）で、位置ごとの変更の理由に使う。
/// そのインスタンスの Concrete（`concrete_path`。AI が渡した schemas の中から、文書の `$schema` が指すものを引いたもの）に
/// 判定の依頼に入れる組があれば、インスタンスより先に、Concrete（Abstract で判定する）の依頼を返す。
#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
pub(crate) fn judgment_event<D: Documents, V: Validator, S: Schemas, T: PromptTexts, R: Records>(
    documents: &D,
    validator: &V,
    schemas: &S,
    texts: &T,
    records: &R,
    document: &Document,
    assessment: &Assessment,
    instance_counts: VerdictCounts,
    concrete_path: Option<&Path>,
    fresh: &[Change],
    next_commands: &NextCommands,
) -> Result<Option<RequestOutcome>, Failure> {
    if assessment.requested.is_empty() {
        return Ok(None);
    }
    if let Some(concrete_path) = concrete_path
        && let Some(content) = documents.read(concrete_path)?
    {
        let abstract_id = schema_id_of(concrete_path, &content)?;
        let concrete_document = Document::new(concrete_path.clone(), content);
        let first = assess(
            validator,
            schemas,
            records,
            &concrete_document,
            &abstract_id,
        )?;
        let carried = first.entries.len().saturating_sub(first.unjudged.len());
        let event = judgment_request(
            texts,
            records,
            &concrete_document,
            &first.subschemas,
            &first.requested,
            carried,
            first.counts,
            &[],
            next_commands,
        )?;
        if let Some(event) = event {
            return Ok(Some(RequestOutcome {
                event,
                concrete_first: Some(concrete_path.clone()),
            }));
        }
    }
    let carried = assessment
        .entries
        .len()
        .saturating_sub(assessment.unjudged.len());
    let event = judgment_request(
        texts,
        records,
        document,
        &assessment.subschemas,
        &assessment.requested,
        carried,
        instance_counts,
        fresh,
        next_commands,
    )?;
    Ok(event.map(|event| RequestOutcome {
        event,
        concrete_first: None,
    }))
}

/// 返す判定の依頼。Concrete の判定を先に求めたときは、その Concrete の path を持つ。
pub(crate) struct RequestOutcome {
    pub event: Event,
    pub concrete_first: Option<Path>,
}

/// Concrete のハッシュが前回の判定のあとに変わったとき、何番の操作で変わったかの文。
/// 変えた操作は、Concrete の path をいまの内容にした操作を、記録から引いて求める。
pub(crate) fn concrete_change_note<D: Documents, R: Records>(
    documents: &D,
    records: &R,
    concrete_path: Option<&Path>,
) -> Result<String, Failure> {
    let Some(concrete_path) = concrete_path else {
        return Ok(
            "Concrete が前回の判定のあとに変わったので、すべての位置を判定し直す".to_owned(),
        );
    };
    let setting = match documents.read(concrete_path)? {
        Some(content) => records.operation_setting(concrete_path, &ContentHash::of(&content))?,
        None => None,
    };
    Ok(match setting {
        Some(operation) => format!(
            "Concrete {concrete_path} が {} の操作で変わったので、すべての位置を判定し直す",
            operation.id
        ),
        None => format!(
            "Concrete {concrete_path} が前回の判定のあとに変わった（変えた操作は記録に無い）ので、すべての位置を判定し直す"
        ),
    })
}

/// `requested` の組があれば、判定の prompt を持つイベントを返す。`carried` は記録の判定を引き継いでいる組の数、`counts` はイベントに載せる件数。
#[expect(
    clippy::too_many_arguments,
    reason = "判定の依頼の材料（文書 ・ サブスキーマ ・ 組 ・ 引き継ぎ ・ 件数 ・ 次にすること）を、呼び出し側が全部そろえる"
)]
pub(crate) fn judgment_request<T: PromptTexts, R: Records>(
    texts: &T,
    records: &R,
    document: &Document,
    subschemas: &[PromptSubschema],
    requested: &[RulePair],
    carried: usize,
    counts: VerdictCounts,
    fresh: &[Change],
    next_commands: &NextCommands,
) -> Result<Option<Event>, Failure> {
    if requested.is_empty() {
        return Ok(None);
    }
    let text = judgment_text(
        texts,
        records,
        document,
        subschemas,
        requested,
        carried,
        fresh,
        next_commands,
    )?;
    Ok(Some(Event::JudgmentRequested { text, counts }))
}
