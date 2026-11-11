//! ユースケース create（作成）。

use semantic_agent_schema_domain::{
    ContentHash, Document, ErrorCode, Failure, OperationId, OperationKind, Path, Reason, Write,
    WriteIntent, convention,
};

use crate::events::event::{Event, WriteResult};
use crate::events::next_commands::NextCommands;
use crate::events::prompt::schema_id_of;
use crate::ports::{Clock, Documents, PromptTexts, Records, Schemas, Validator, WriteLock};
use crate::use_cases::assess::{assess, judgment_event};
use crate::use_cases::commit::{commit, violations_failure};

/// 作成の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateInput {
    /// 作成先の path。
    pub path: Path,
    /// 書く内容。`$schema` が従う具体スキーマを指す。
    pub content: Vec<u8>,
    /// 作成の理由。すべての位置の change に付く。
    pub reason: Reason,
    /// 作る文書が従う Concrete のファイルの path（AI が渡した schemas の中から引いたもの）。引けなければ `None`。
    pub concrete_path: Option<Path>,
    pub next_commands: NextCommands,
}

/// 操作の id を `<種類>:<通し番号>` で作る。
pub(crate) fn operation_id(kind: OperationKind, sequence: u64) -> Result<OperationId, Failure> {
    if sequence == 0 {
        return Err(Failure::new(
            ErrorCode::ArgumentsInvalid,
            "",
            "操作の通し番号が 0 である".to_owned(),
            "1 以上の通し番号を指定し直す",
        ));
    }
    OperationId::new(&format!("{}:{sequence}", kind.as_str()))
}

/// 文書を作る。
///
/// 事前：作成先の path と、従う具体スキーマ（`$schema`）が決まっている。
/// 成功：path に文書が在る。ハッシュは内容から決まる。機械的な検証を通っている。作法を確かめた Write で書く。
/// 記録に意図と確定が残り、ルートを含むすべての位置が、作成の理由つきの add の change として残る。
/// 判定を求める組があれば、判定の prompt を持つイベントも返す。
/// 失敗：path に文書は作られない。通し番号も使わない。path に文書が在れば `file_exists`（書く直前にも確かめる）、
/// 検証に通らなければ `schema_violation`。
#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
pub fn create<
    L: WriteLock,
    D: Documents,
    V: Validator,
    S: Schemas,
    T: PromptTexts,
    R: Records,
    C: Clock,
>(
    lock: &L,
    documents: &mut D,
    validator: &V,
    schemas: &S,
    texts: &T,
    records: &mut R,
    clock: &C,
    input: CreateInput,
) -> Result<Vec<Event>, Failure> {
    if documents.read(&input.path)?.is_some() {
        return Err(Failure::new(
            ErrorCode::FileExists,
            input.path.as_str(),
            format!("{} には、すでに文書が在る", input.path),
            "別の path を指定するか、update で更新する",
        ));
    }
    let schema_id = schema_id_of(&input.path, &input.content)?;
    let document = Document::new(input.path.clone(), input.content);
    let violations = validator.check(&schema_id, &document)?;
    if !violations.is_empty() {
        return Err(violations_failure(input.path.as_str(), &violations));
    }
    let assessment = assess(validator, schemas, &*records, &document, &schema_id)?;
    let changes = document.creation_changes(&input.reason)?;
    let request = judgment_event(
        &*documents,
        validator,
        schemas,
        texts,
        &*records,
        &document,
        &assessment,
        assessment.counts,
        input.concrete_path.as_ref(),
        &changes,
        &input.next_commands,
    )?
    .map(|outcome| outcome.event);
    let conformance = convention::check(document, &[])?;
    // まだ無いファイルの内容として、空の内容のハッシュを期待値にする（作成は、ファイルが無いことを確かめる）。
    let write = Write::new(conformance, ContentHash::of(&[]));
    // 通し番号は、書くと決まった所で払い出す。断った操作は番号を使わない。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Create, sequence)?;
    let intent = WriteIntent {
        id,
        kind: OperationKind::Create,
        path: input.path.clone(),
        schema_id: schema_id.clone(),
        concrete_hash: assessment.concrete_hash.clone(),
        content_hash: write.document().hash().clone(),
        changes,
    };
    commit(lock, documents, records, clock, &intent, &write)?;
    let mut events = vec![Event::Created(WriteResult {
        sequence,
        path: input.path.clone(),
        schema_id,
        content_hash: write.document().hash().clone(),
        // 判定の prompt が続くときは、続く prompt が次にすることを持つので、ここには置かない。
        next: match request {
            Some(_) => None,
            None => Some(input.next_commands.semantic_validate(input.path.as_str())),
        },
        instruction: request.as_ref().map(|_| {
            format!(
                "{} を書いた。判定していない組がある。{}",
                input.path,
                crate::use_cases::validation_report::FOLLOWED_BY_JUDGMENT_REQUEST
            )
        }),
    })];
    events.extend(request);
    Ok(events)
}
