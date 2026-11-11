//! ユースケース validate（検証）。

use semantic_agent_schema_domain::{Document, Failure, OperationKind, Path, Validation};

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{not_found, schema_id_of};
use crate::ports::{Clock, Documents, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::{Assessment, assess, judgment_request, machine_violations};
use crate::use_cases::create::operation_id;
use crate::use_cases::validation_report::{Identity, build_report};

/// 検証の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidateInput {
    pub path: Path,
    pub next_commands: NextCommands,
}

/// 文書を検証する。
///
/// 事前：対象の文書が作成済みである。
/// 成功：検証（集約）が 1 件追記される。機械的な検証の結果と、網羅の状況（判定済み ・ 違反 ・ 未判定の件数）が
/// validated で返る。件数は、いまの評価から作った組と記録の判定から、その場で導く。判定を求める組があれば、
/// 判定の prompt を持つ judgment_requested も返す。文書は変わらない。
/// 失敗：文書は変わらない。文書が無ければ `file_not_found`。
/// 機械的な違反は失敗でなく結果で、validated の違反と件数に載る。
pub fn validate<D: Documents, V: Validator, S: Schemas, T: PromptTexts, R: Records, C: Clock>(
    documents: &D,
    validator: &V,
    schemas: &S,
    texts: &T,
    records: &mut R,
    clock: &C,
    input: ValidateInput,
) -> Result<Vec<Event>, Failure> {
    let content = documents
        .read(&input.path)?
        .ok_or_else(|| not_found(&input.path))?;
    let schema_id = schema_id_of(&input.path, &content)?;
    let document = Document::new(input.path.clone(), content);
    let violations = machine_violations(validator, &schema_id, &document)?;
    let Assessment {
        subschemas,
        entries,
        found,
        concrete_hash,
        ..
    } = assess(validator, schemas, &*records, &document, &schema_id)?;
    // 参照する判定は、いまの組に当たる記録の判定。組の並びで参照する。
    let referenced: Vec<_> = entries
        .iter()
        .filter_map(|(_, target)| found.get(target).cloned())
        .collect();
    // 通し番号は、記録を追記すると決まった所で払い出す。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Validate, sequence)?;
    let validation = Validation::new(
        id,
        OperationKind::Validate,
        &document,
        &schema_id,
        concrete_hash,
        violations.clone(),
        &referenced,
        &entries,
    )?;
    // 参照する判定は前の操作で出した記録の判定で、この操作で新しく受け取った判定は無い。
    records.append_validation(&validation, &[], &document, clock.now())?;
    let mut result = build_report(
        Identity {
            sequence,
            path: input.path.clone(),
            schema_id,
            content_hash: document.hash().clone(),
        },
        violations,
        &entries,
        found,
        &input.next_commands,
    );
    let request = judgment_request(
        texts,
        &document,
        &subschemas,
        &result.unjudged_pairs,
        result.judged_pairs.len(),
        result.counts,
        &input.next_commands,
    )?;
    if request.is_some() {
        result.followed_by_judgment_request();
    }
    let mut events = vec![Event::Validated(result)];
    events.extend(request);
    Ok(events)
}
