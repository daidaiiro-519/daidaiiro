//! ユースケース improve（x-prompt の改善）。いまの Concrete について、記録の判定を位置ごとに集め、改善の依頼を返す。
//! 記録しない。文書も記録も変えない。

use std::collections::BTreeMap;

use semantic_agent_schema_domain::{
    Concrete, Document, DocumentNow, Failure, ImprovementPosition, ImprovementRequest, Judgment,
    Path, Pointer, RuleSection, SkipReason, SkippedText, SubschemaRules, UpdateRequest, Verdict,
    gather_improvement_material, value_now,
};

use crate::events::event::Event;
use crate::events::next_commands::{NextCommands, Surface};
use crate::events::prompt::{Loaded, purpose_of, schema_id_in_json, schema_id_of};
use crate::ports::{Documents, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::{assess, judgment_request};
use crate::use_cases::subschema::PromptSubschema;

/// 改善の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImproveInput {
    /// 改善する Concrete の `$id`。
    pub schema_id: String,
    /// その Concrete のファイルの path。`--schemas` の中から、`$id` で引いたもの。
    pub concrete_path: Path,
    pub next_commands: NextCommands,
}

/// 改善の依頼を返す。
///
/// 事前：Concrete のファイル（`concrete_path`）が決まっている。
/// 成功：いまの Concrete（内容のハッシュ）の判定を、x-prompt の位置ごとにまとめた依頼が `improvement_requested` で返る。
/// Concrete に判定の無い組があれば、先に Concrete の判定の依頼（`judgment_requested`）を返す。
/// 集まるものが無ければ、`nothing_to_improve`（next を付けない）。
/// 失敗：文書も記録も変わらない。Concrete が無ければ `schema_not_found`。記録を開けなければ `record_unavailable`。
pub fn improve<D: Documents, V: Validator, S: Schemas, T: PromptTexts, R: Records>(
    documents: &D,
    validator: &V,
    schemas: &S,
    texts: &T,
    records: &R,
    input: &ImproveInput,
) -> Result<Event, Failure> {
    let content = documents
        .read(&input.concrete_path)?
        .ok_or_else(|| crate::events::prompt::not_found(&input.concrete_path))?;
    let abstract_id = schema_id_of(&input.concrete_path, &content)?;
    let concrete_document = Document::new(input.concrete_path.clone(), content);
    let first = assess(
        validator,
        schemas,
        records,
        &concrete_document,
        &abstract_id,
    )?;
    let carried = first.entries.len().saturating_sub(first.unjudged.len());
    if let Some(event) = judgment_request(
        texts,
        records,
        &concrete_document,
        &first.subschemas,
        &first.requested,
        carried,
        first.counts,
        &[],
        &input.next_commands,
    )? {
        return Ok(event);
    }
    // 判定の順は、組の順（記録の判定は対象で引いた表なので、順を持たない）。
    let concrete_judgments: Vec<Judgment> = first
        .entries
        .iter()
        .filter_map(|(_, target)| first.found.get(target).cloned())
        .collect();
    let loaded = Loaded::load(schemas, &input.schema_id)?;
    let subschemas = loaded.subschemas();
    let digest = Concrete::new(loaded.root(), &loaded.definitions)?
        .digest()
        .clone();
    let document_judgments = records.judgments_of_concrete(&digest)?;
    let states = document_states(documents, &input.schema_id, &document_judgments)?;
    let rules: Vec<SubschemaRules> = subschemas.iter().map(rules_of).collect();
    let material = gather_improvement_material(
        &input.concrete_path,
        &concrete_judgments,
        &document_judgments,
        &rules,
        |path, location| {
            states
                .get(&(path.as_str().to_owned(), location.as_str().to_owned()))
                .cloned()
                .unwrap_or(DocumentNow::Absent)
        },
    );
    let skipped: Vec<SkippedText> = material
        .skipped
        .iter()
        .map(|item| SkippedText {
            path: item.path.as_str().to_owned(),
            why: skip_text(&item.reason),
        })
        .collect();
    if material.is_empty() {
        return Ok(Event::NothingToImprove {
            schema_id: input.schema_id.clone(),
            instruction: nothing_text(&input.concrete_path, &skipped),
        });
    }
    let positions: Vec<ImprovementPosition> = material
        .positions
        .into_iter()
        .map(|found| {
            let owner = subschemas
                .iter()
                .find(|sub| sub.keyword_location() == found.keyword_location);
            ImprovementPosition {
                meaning: owner
                    .map(|sub| sub.meaning().to_owned())
                    .unwrap_or_default(),
                rules: owner.map(sections_of).unwrap_or_default(),
                keyword_location: found.keyword_location,
                concrete_violated: found.concrete_violated,
                unverified: found.unverified,
            }
        })
        .collect();
    let example_location = positions.first().map_or_else(String::new, |position| {
        format!(
            "{}/x-prompt/meaning",
            position.keyword_location.trim_start_matches('#')
        )
    });
    let request = ImprovementRequest {
        schema_id: input.schema_id.clone(),
        concrete_path: input.concrete_path.as_str().to_owned(),
        next: input.next_commands.update(input.concrete_path.as_str()),
        mcp: input.next_commands.surface == Surface::Mcp,
        purpose: purpose_of(&subschemas),
        positions,
        skipped,
        example: UpdateRequest::example_of(&example_location),
    };
    Ok(Event::ImprovementRequested(
        texts.improvement_request(&request)?,
    ))
}

fn rules_of(sub: &PromptSubschema) -> SubschemaRules {
    SubschemaRules {
        keyword_location: sub.keyword_location().to_owned(),
        rule_ids: sub
            .rules()
            .iter()
            .filter_map(|rule| rule.get("id").and_then(serde_json::Value::as_str))
            .map(str::to_owned)
            .collect(),
    }
}

fn sections_of(sub: &PromptSubschema) -> Vec<RuleSection> {
    sub.rules()
        .iter()
        .map(|rule| RuleSection::from_rule(rule, sub.meaning()))
        .collect()
}

/// 文書のいまの状態。unverified の判定が当たる（path, 位置）ごとに求める。文書は 1 つずつ読み、読み終えたら手放す。
fn document_states<D: Documents>(
    documents: &D,
    schema_id: &str,
    judgments: &[Judgment],
) -> Result<BTreeMap<(String, String), DocumentNow>, Failure> {
    let mut by_path: BTreeMap<String, (Path, Vec<Pointer>)> = BTreeMap::new();
    for judgment in judgments
        .iter()
        .filter(|judgment| judgment.verdict() == Verdict::Unverified)
    {
        let target = judgment.target();
        by_path
            .entry(target.path().as_str().to_owned())
            .or_insert_with(|| (target.path().clone(), Vec::new()))
            .1
            .push(target.instance_location().clone());
    }
    let mut states = BTreeMap::new();
    for (name, (path, locations)) in by_path {
        let Some(content) = documents.read(&path)? else {
            for location in locations {
                states.insert(
                    (name.clone(), location.as_str().to_owned()),
                    DocumentNow::Absent,
                );
            }
            continue;
        };
        let followed = schema_id_in_json(&content).ok().flatten();
        if followed.as_deref() != Some(schema_id) {
            let other = DocumentNow::OtherConcrete(followed.unwrap_or_default());
            for location in locations {
                states.insert((name.clone(), location.as_str().to_owned()), other.clone());
            }
            continue;
        }
        let document = Document::new(path, content);
        let root = document.json()?;
        for location in locations {
            let state = match value_now(&root, &location) {
                Some(value) => DocumentNow::Present { value },
                None => DocumentNow::Moved,
            };
            states.insert((name.clone(), location.as_str().to_owned()), state);
        }
        document.release_json();
    }
    Ok(states)
}

fn skip_text(reason: &SkipReason) -> String {
    match reason {
        SkipReason::Absent => "文書がいまは無い".to_owned(),
        SkipReason::Moved => "判定した位置が、文書のいまの内容に無い（移った）".to_owned(),
        SkipReason::OtherConcrete(id) if id.is_empty() => {
            "`$schema` が読めず、この Concrete に従っているか分からない".to_owned()
        }
        SkipReason::OtherConcrete(id) => format!("別の Concrete（`{id}`）に従う"),
    }
}

fn nothing_text(concrete_path: &Path, skipped: &[SkippedText]) -> String {
    let mut text = format!(
        "{concrete_path} に、改善するものが無い。いまの Concrete を Abstract で判定した violated も、従う文書の unverified も、記録に無い"
    );
    if !skipped.is_empty() {
        let list: Vec<String> = skipped
            .iter()
            .map(|item| format!("{}（{}）", item.path, item.why))
            .collect();
        text.push_str(&format!("。集めなかった文書：{}", list.join("、")));
    }
    text
}
