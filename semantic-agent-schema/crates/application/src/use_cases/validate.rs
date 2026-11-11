//! ユースケース validate（検証）。

use semantic_agent_schema_domain::{Document, Failure, Operation, OperationKind, Path};

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{not_found, schema_id_of, update_requested};
use crate::ports::{Clock, Documents, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::{
    Assessment, assess, concrete_change_note, judgment_event, machine_violations,
};
use crate::use_cases::create::operation_id;
use crate::use_cases::validation_report::{Identity, build_report};

/// 検証の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidateInput {
    pub path: Path,
    /// 文書が従う Concrete のファイルの path。AI が渡した schemas の中から、文書の `$schema` が指すものを引いたもの。
    /// 引けなければ `None`（Concrete の判定を先に求めない）。
    pub concrete_path: Option<Path>,
    pub next_commands: NextCommands,
}

/// 文書を検証する。
///
/// 事前：対象の文書が作成済みである。
/// 成功：検証（集約）が 1 件追記される。機械的な検証の結果と、網羅の状況（判定済み ・ 違反 ・ 未判定の件数）が
/// validated で返る。件数は、いまの評価から作った組と記録の判定から、その場で導く。判定を求める組があれば、
/// 判定の prompt を持つ judgment_requested も返す。Concrete に判定の依頼に入れる組があれば、先に Concrete の依頼を返す。
/// Concrete のハッシュが前回の判定のときと違えば、何番の操作で変わったかを instruction に書く。
/// violated があれば、直す依頼（update_requested）も続けて返す。文書は変わらない。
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
    let assessment = assess(validator, schemas, &*records, &document, &schema_id)?;
    let Assessment {
        entries,
        found,
        concrete_hash,
        requested,
        ..
    } = &assessment;
    // 参照する判定は、いまの組に当たる記録の判定。組の並びで参照する。
    let referenced: Vec<_> = entries
        .iter()
        .filter_map(|(_, target)| found.get(target).cloned())
        .collect();
    // 通し番号は、記録を追記すると決まった所で払い出す。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Validate, sequence)?;
    let operation = Operation::new(
        id,
        OperationKind::Validate,
        &document,
        &schema_id,
        concrete_hash.clone(),
        violations.clone(),
        &referenced,
        entries,
        requested,
    )?;
    // 参照する判定は前の操作で出した記録の判定で、この操作で新しく受け取った判定は無い。
    records.append_operation(&operation, &[], &document, clock.now())?;
    let mut result = build_report(
        Identity {
            sequence,
            path: input.path.clone(),
            schema_id,
            content_hash: document.hash().clone(),
        },
        violations.clone(),
        entries,
        found.clone(),
        &input.next_commands,
    );
    let request = judgment_event(
        documents,
        validator,
        schemas,
        texts,
        &*records,
        &document,
        &assessment,
        result.counts,
        input.concrete_path.as_ref(),
        &[],
        &input.next_commands,
    )?;
    if let Some(outcome) = &request {
        let change = match assessment.concrete_changed {
            true => Some(concrete_change_note(
                documents,
                &*records,
                input.concrete_path.as_ref(),
            )?),
            false => None,
        };
        result.followed_by_judgment_request(outcome.concrete_first.as_ref(), change.as_deref());
    }
    let violated = result.counts.violated > 0;
    let mut events = vec![Event::Validated(result)];
    events.extend(request.map(|outcome| outcome.event));
    if violated {
        events.push(update_requested(
            documents,
            validator,
            schemas,
            &*records,
            texts,
            &input.path,
            &violations,
            &input.next_commands,
        )?);
    }
    Ok(events)
}
