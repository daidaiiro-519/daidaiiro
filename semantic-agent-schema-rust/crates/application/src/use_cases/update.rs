//! ユースケース update（更新）。

use semantic_agent_schema_domain::{
    ContentHash, Document, Failure, OperationKind, Path, Write, WriteIntent, convention,
};

use crate::events::event::{Event, WriteResult};
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{not_found, schema_id_of};
use crate::ports::{Clock, Documents, Patcher, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::{assess, judgment_event};
use crate::use_cases::commit::{commit, violations_failure};
use crate::use_cases::create::operation_id;

/// 更新の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInput {
    pub path: Path,
    /// 呼び出し側が最後に読んだ内容のハッシュ。
    pub expected: ContentHash,
    /// JSON Patch（RFC 6902）の文書の文字列。
    pub patch: String,
    pub next_commands: NextCommands,
}

/// 文書を更新する。
///
/// 事前：対象の文書が作成済みで、呼び出し側が最後に読んだ内容のハッシュ（`expected`）を持っている。
/// 成功：文書は差分を適用した内容になる。ハッシュは新しい内容から決まる。変更の 1 件が位置ごとに記録される。
/// 内容は機械的な検証を通っている。
/// 失敗：`expected` が現在のハッシュと違えば `hash_mismatch` で、文書は変わらない。
#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
pub fn update<
    D: Documents,
    V: Validator,
    S: Schemas,
    T: PromptTexts,
    P: Patcher,
    R: Records,
    C: Clock,
>(
    documents: &mut D,
    validator: &V,
    schemas: &S,
    texts: &T,
    patcher: &P,
    records: &mut R,
    clock: &C,
    input: UpdateInput,
) -> Result<Vec<Event>, Failure> {
    let content = documents
        .read(&input.path)?
        .ok_or_else(|| not_found(&input.path))?;
    let current = Document::new(input.path.clone(), content);
    current.verify_hash(&input.expected)?;
    let schema_id = schema_id_of(&input.path, current.content())?;
    let patched = patcher.apply(current.content(), &input.patch)?;
    let document = Document::new(input.path.clone(), patched.content);
    let violations = validator.check(&schema_id, &document)?;
    if !violations.is_empty() {
        return Err(violations_failure(input.path.as_str(), &violations));
    }
    let assessment = assess(validator, schemas, &*records, &document, &schema_id)?;
    let request = judgment_event(texts, &document, &assessment, &input.next_commands)?;
    let conformance = convention::check(document, &[])?;
    let write = Write::new(conformance, input.expected.clone());
    // 通し番号は、書くと決まった所で払い出す。断った操作は番号を使わない。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Update, sequence)?;
    let intent = WriteIntent {
        id,
        kind: OperationKind::Update,
        path: input.path.clone(),
        schema_id: schema_id.clone(),
        content_hash: write.document().hash().clone(),
        changes: patched.changes,
    };
    commit(documents, records, clock, &intent, &write)?;
    let mut events = vec![Event::Updated(WriteResult {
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
