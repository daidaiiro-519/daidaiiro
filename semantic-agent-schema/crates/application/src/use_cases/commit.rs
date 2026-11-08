//! 書き込みの順。意図の行 → 文書（一時ファイル ・ fsync ・ 名前の変更）→ 確定の行。

use semantic_agent_schema_domain::{Failure, Violation, Write, WriteIntent};

use crate::ports::{Clock, Documents, Records};

/// 1 つの文書を書く。順は、記録に意図の行 → 一時ファイルへ書く → fsync → 名前の変更 → 記録に確定の行。
///
/// - 一時ファイルの書き込み、fsync、名前の変更のどれかで失敗したら、一時ファイルを消して失敗を返す。
///   文書は書きかけにならない。意図の行は残り、確定の行が無いので、読むときに報告される。
/// - 確定の行で失敗したら、文書は新しい内容のまま、失敗を返す。確定の行が無いので、読むときに報告される。
///   自動では直さない。
pub(crate) fn commit<D: Documents, R: Records, C: Clock>(
    documents: &mut D,
    records: &mut R,
    clock: &C,
    intent: &WriteIntent,
    write: &Write,
) -> Result<(), Failure> {
    records.write_intent(intent, clock.now())?;
    if let Err(failure) = place(documents, write) {
        // 片付けの失敗は、元の失敗を隠さないよう捨てる。残った一時ファイルは文書ではない。
        let _ = documents.remove_temporary(write.document().path());
        return Err(failure);
    }
    records.write_confirmation(&intent.id, clock.now())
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
