//! ユースケース update（更新）。

use semantic_agent_schema_domain::{
    Document, Failure, OperationKind, Path, Pointer, Write, WriteIntent, convention,
    link_fixed_violations,
};

use crate::events::event::{Event, WriteResult};
use crate::events::next_commands::NextCommands;
use crate::events::prompt::{not_found, schema_id_of};
use crate::ports::{
    Clock, Documents, Patcher, PromptTexts, Records, Schemas, Validator, WriteLock,
};
use crate::use_cases::assess::{assess, judgment_event};
use crate::use_cases::commit::{commit, violations_failure};
use crate::use_cases::create::operation_id;

/// 更新の入力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInput {
    pub path: Path,
    /// JSON Patch（RFC 6902）の文書の文字列。値を変える操作は、その操作の理由（`reason`）を持つ。
    pub patch: String,
    /// 更新する文書が従う Concrete のファイルの path（AI が渡した schemas の中から引いたもの）。引けなければ `None`。
    pub concrete_path: Option<Path>,
    pub next_commands: NextCommands,
}

/// 文書を更新する。
///
/// 事前：対象の文書が作成済みである。ハッシュは引数で受け取らず、このコマンドの中で最初に読んだ内容のハッシュを使う。
/// 成功：文書は差分を適用した内容になる。ハッシュは新しい内容から決まる。適用した操作ごとに、その操作の理由つきの change が
/// 位置ごとに記録される。変わった位置の最新の判定が violated なら、その change は判定と結び付く。内容は機械的な検証を通っている。
/// 失敗：書く直前のファイルのハッシュが、最初に読んだ内容のハッシュと違えば `hash_mismatch` で、文書は変わらず、確定も追記しない。
#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
pub fn update<
    L: WriteLock,
    D: Documents,
    V: Validator,
    S: Schemas,
    T: PromptTexts,
    P: Patcher,
    R: Records,
    C: Clock,
>(
    lock: &L,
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
    let schema_id = schema_id_of(&input.path, current.content())?;
    let patched = patcher.apply(current.content(), &input.patch)?;
    let document = Document::new(input.path.clone(), patched.content);
    let violations = validator.check(&schema_id, &document)?;
    if !violations.is_empty() {
        return Err(violations_failure(input.path.as_str(), &violations));
    }
    let assessment = assess(validator, schemas, &*records, &document, &schema_id)?;
    let changed: Vec<Pointer> = patched
        .changes
        .iter()
        .map(|change| change.instance_location().clone())
        .collect();
    let latest = records.latest_judgments(&input.path, &changed)?;
    let changes = link_fixed_violations(patched.changes, &latest);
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
    // 期待するハッシュは、このコマンドの中で最初に読んだ内容のハッシュ。書く直前に、いまのファイルと照らす。
    let write = Write::new(conformance, current.hash().clone());
    // 通し番号は、書くと決まった所で払い出す。断った操作は番号を使わない。
    let sequence = records.next_sequence()?;
    let id = operation_id(OperationKind::Update, sequence)?;
    let intent = WriteIntent {
        id,
        kind: OperationKind::Update,
        path: input.path.clone(),
        schema_id: schema_id.clone(),
        concrete_hash: assessment.concrete_hash.clone(),
        content_hash: write.document().hash().clone(),
        changes,
    };
    commit(lock, documents, records, clock, &intent, &write)?;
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
