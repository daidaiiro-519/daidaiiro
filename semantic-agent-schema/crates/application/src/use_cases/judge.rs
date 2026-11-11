//! ユースケース judge（判定）。AI が返した判定の response を受け取って記録する。

use semantic_agent_schema_domain::{
    ContentHash, Document, ErrorCode, Failure, JudgedBy, Operation, OperationKind, Path, Pointer,
    ReceivedJudgment, RulePair, Verdict, receive_judgments,
};
use serde_json::Value;

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{not_found, schema_id_of, update_requested};
use crate::ports::{Clock, Documents, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::{Assessment, assess, machine_violations};
use crate::use_cases::create::operation_id;
use crate::use_cases::validation_report::{Identity, NextAction, build_report};

/// 判定の response（judgment-response.schema.json の形）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgmentResponse {
    /// prompt から写した、判定した内容のハッシュ。
    pub content_hash: ContentHash,
    pub judgments: Vec<ReceivedJudgment>,
}

impl JudgmentResponse {
    /// response の JSON の文字列から読む。スキーマへの適合は、呼び出し側が先に検査する。
    /// JSON として読めなければ `invalid_json`、形が違えば `response_mismatch`。
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let value: Value = serde_json::from_str(text).map_err(|error| {
            Failure::new(
                ErrorCode::InvalidJson,
                "",
                format!("判定の response が JSON として読めない（{error}）"),
                "JSON の文法を直して、同じコマンドをもう一度実行する",
            )
        })?;
        let content_hash = value
            .get("contentHash")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("contentHash が無い"))?;
        let items = value
            .get("judgments")
            .and_then(Value::as_array)
            .ok_or_else(|| shape("judgments が無い"))?;
        let judgments = items
            .iter()
            .map(received_judgment_of)
            .collect::<Result<Vec<ReceivedJudgment>, Failure>>()?;
        Ok(Self {
            content_hash: ContentHash::parse(content_hash)?,
            judgments,
        })
    }
}

fn shape(what: &str) -> Failure {
    Failure::new(
        ErrorCode::ResponseMismatch,
        "",
        format!("判定の response の形が違う（{what}）"),
        "judgment-response のスキーマに従う response を作って、同じコマンドをもう一度実行する",
    )
}

fn received_judgment_of(item: &Value) -> Result<ReceivedJudgment, Failure> {
    let text = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| shape(&format!("judgments の要素に {key} が無い")))
    };
    Ok(ReceivedJudgment {
        rule_id: text("rule")?.to_owned(),
        instance_location: Pointer::new(text("instanceLocation")?)?,
        verdict: Verdict::parse(text("verdict")?)?,
        reason: text("reason")?.to_owned(),
    })
}

/// 判定の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgeInput {
    pub path: Path,
    pub response: JudgmentResponse,
    pub next_commands: NextCommands,
}

/// 判定の response を受け取って記録する。
///
/// 事前：検証か更新が実行済みで、判定を求める組が返されている。
/// 成功：受け取った判定が、判定の対象つきで保存され、検証（集約）に判定への参照が追記される。
/// 受け付ける組は、いまの評価で特定できる組（rule と instance location）で、判定済みの組でもよい。判定済みの組は、
/// 判定し直しを追記し、後のものを使う。判定した時点の内容は、次の変更点の基準になる。
/// 網羅の状況は judged で返る。件数は、記録の判定と受け取った判定から、その場で導く。
/// violated があれば、judged に続けて、直す依頼（update_requested）を返す。
/// 失敗：いまの評価で特定できない組を含む response は保存されない（`response_mismatch`）。
/// response のハッシュが文書のいまのハッシュと違えば `hash_mismatch`。
pub fn judge<D: Documents, V: Validator, S: Schemas, T: PromptTexts, R: Records, C: Clock>(
    documents: &D,
    validator: &V,
    schemas: &S,
    texts: &T,
    records: &mut R,
    clock: &C,
    input: JudgeInput,
) -> Result<Vec<Event>, Failure> {
    let content = documents
        .read(&input.path)?
        .ok_or_else(|| not_found(&input.path))?;
    let schema_id = schema_id_of(&input.path, &content)?;
    let document = Document::new(input.path.clone(), content);
    let violations = machine_violations(validator, &schema_id, &document)?;
    let Assessment {
        entries,
        mut found,
        concrete,
        concrete_hash,
        requested,
        ..
    } = assess(validator, schemas, &*records, &document, &schema_id)?;
    let accepted = match concrete {
        Some(concrete) => receive_judgments(
            &concrete,
            &document,
            &input.response.content_hash,
            entries
                .iter()
                .map(|(pair, _)| pair.clone())
                .collect::<Vec<RulePair>>(),
            &input.response.judgments,
            JudgedBy::Ai,
        )?,
        None => accept_without_pairs(&document, &input.response)?,
    };
    let received = accepted.clone();
    for judgment in accepted {
        found.insert(judgment.target().clone(), judgment);
    }
    let referenced: Vec<_> = entries
        .iter()
        .filter_map(|(_, target)| found.get(target).cloned())
        .collect();
    // 通し番号は、記録を追記すると決まった所で払い出す。受け取りを断った操作は番号を使わない。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Judge, sequence)?;
    let operation = Operation::new(
        id,
        OperationKind::Judge,
        &document,
        &schema_id,
        concrete_hash,
        violations.clone(),
        &referenced,
        &entries,
        &requested,
    )?;
    // 判定の行になるのは、今回新しく受け取った判定だけ。
    records.append_operation(&operation, &received, &document, clock.now())?;
    let mut result = build_report(
        Identity {
            sequence,
            path: input.path.clone(),
            schema_id,
            content_hash: document.hash().clone(),
        },
        violations.clone(),
        &entries,
        found,
        &input.next_commands,
    );
    // 判定できなかった組は、止めずに記録する。x-prompt の改善は依頼があったときに行うので、知らせるだけで next は付けない。
    if result.next_action.is_none() && result.counts.unverified > 0 {
        result.next_action = Some(NextAction {
            instruction:
                "判定できなかった組を記録した。x-prompt の改善は、依頼があったときに improve で集める"
                    .to_owned(),
            next: None,
        });
    }
    let violated = result.counts.violated > 0;
    let mut events = vec![Event::Judged(result)];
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

/// 具体スキーマでない文書には、判定する組が無い。ハッシュを照らし、判定が渡されていれば拒否する。
fn accept_without_pairs(
    document: &Document,
    response: &JudgmentResponse,
) -> Result<Vec<semantic_agent_schema_domain::Judgment>, Failure> {
    document.verify_hash(&response.content_hash)?;
    if response.judgments.is_empty() {
        return Ok(Vec::new());
    }
    Err(Failure::new(
        ErrorCode::ResponseMismatch,
        document.path().as_str(),
        format!(
            "{} には判定する組が無いのに、判定が渡された",
            document.path()
        ),
        "validate で判定の依頼を受け取り直して、求められた組だけに答える response を作る",
    ))
}
