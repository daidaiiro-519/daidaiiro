//! 書き込みの順。ロックを取る → 意図と change の行 → 書く直前のハッシュの確かめ → 文書（一時ファイル ・ fsync ・ 名前の変更）→ 確定の行。

use semantic_agent_schema_domain::{
    Document, ErrorCode, Failure, OperationKind, Violation, Write, WriteIntent,
};

use crate::events::prompt::not_found;
use crate::ports::{Clock, Documents, Records, WriteLock};

/// 1 つの文書を書く。順は、ロックを取る → 記録に意図と change の行 → 書く直前にいまのファイルのハッシュを読んで照らす →
/// 一時ファイルへ書く → fsync → 名前の変更 → 記録に確定の行。ロックは、確定の行を書いたあとに放す。
///
/// - 作成は、書く直前にファイルが在れば `file_exists`。更新は、いまのファイルのハッシュが `write` の期待するハッシュと違えば
///   `hash_mismatch`（ファイルが無ければ `file_not_found`）。どちらも文書を書かず、確定の行も書かない。
/// - 意図の行を書く前にも、同じ確かめをする。ロックを取る前に別の書き手が書き終えていたとき、断られる要求が
///   確定の無い意図を残さないためである。外のエディターが、その後に変えたときは、書く直前の確かめが断る。
/// - 一時ファイルの書き込み、fsync、名前の変更のどれかで失敗したら、一時ファイルを消して失敗を返す。
///   文書は書きかけにならない。意図の行は残り、確定の行が無いので、読むときに報告される。
/// - 確定の行で失敗したら、文書は新しい内容のまま、失敗を返す。確定の行が無いので、読むときに報告される。
///   自動では直さない。
pub(crate) fn commit<L: WriteLock, D: Documents, R: Records, C: Clock>(
    lock: &L,
    documents: &mut D,
    records: &mut R,
    clock: &C,
    intent: &WriteIntent,
    write: &Write,
) -> Result<(), Failure> {
    let _guard = lock.acquire()?;
    verify_current(documents, intent.kind, write)?;
    records.write_intent(intent, clock.now())?;
    verify_current(documents, intent.kind, write)?;
    if let Err(failure) = place(documents, write) {
        // 片付けの失敗は、元の失敗を隠さないよう捨てる。残った一時ファイルは文書ではない。
        let _ = documents.remove_temporary(write.document().path());
        return Err(failure);
    }
    records.write_confirmation(&intent.id, clock.now())
}

/// いまのファイルの状態が、書いてよい状態か確かめる。作成はファイルが無いこと、更新はハッシュが期待と同じこと。
fn verify_current<D: Documents>(
    documents: &D,
    kind: OperationKind,
    write: &Write,
) -> Result<(), Failure> {
    let path = write.document().path();
    let current = documents.read(path)?;
    match (kind, current) {
        (OperationKind::Create, Some(_)) => Err(Failure::new(
            ErrorCode::FileExists,
            path.as_str(),
            format!("{path} には、すでに文書が在る"),
            "別の path を指定するか、update で更新する",
        )),
        (OperationKind::Create, None) => Ok(()),
        (_, None) => Err(not_found(path)),
        (_, Some(content)) => {
            Document::new(path.clone(), content).verify_hash(write.expected_hash())
        }
    }
}

fn place<D: Documents>(documents: &mut D, write: &Write) -> Result<(), Failure> {
    let document = write.document();
    documents.write_temporary(document.path(), document.content())?;
    documents.sync_temporary(document.path())?;
    documents.rename_temporary(document.path())
}

/// 違反の一覧を、`schema_violation` の Failure 1 件にする。
pub(crate) fn violations_failure(path: &str, violations: &[Violation]) -> Failure {
    let lines: Vec<String> = violations
        .iter()
        .map(|violation| {
            format!(
                "{}（位置 {}）：{}",
                violation.keyword_location(),
                violation.instance_location(),
                violation.message()
            )
        })
        .collect();
    let failure = Failure::new(
        semantic_agent_schema_domain::ErrorCode::SchemaViolation,
        path,
        format!(
            "{path} が具体スキーマに違反している：{}",
            lines.join(" ／ ")
        ),
        "違反した位置の値を直して、同じコマンドをもう一度実行する",
    );
    // 位置は、最初の違反のもの。ほかの違反は文面に並べている。
    match violations.first() {
        Some(first) => failure
            .with_instance_location(first.instance_location().clone())
            .with_keyword_location(first.keyword_location().to_owned()),
        None => failure,
    }
}
