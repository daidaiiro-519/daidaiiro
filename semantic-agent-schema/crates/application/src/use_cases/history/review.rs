//! ユースケース review（変更の確認）。最後のコミット（HEAD）からの変更を、変わった位置ごとに、
//! 前 ・ 後 ・ 変更の理由 ・ 操作の番号 ・ 直した violated ・ いまの判定と理由と並べて、HTML の 1 枚にする。
//!
//! 文書は、描画と同じく Concrete の x-view のテンプレートとデザイントークンで描く。変わった位置の一覧は、
//! テンプレートが `changes` として引ける値で渡す（ハイライトは使う側のテンプレートが行う）。その横に、
//! 基盤が持つ枠のページで、位置ごとのカードを並べる。枠の色と文字の大きさは、デザインシステムのデザイントークンから引く。
//!
//! 補完のユースケースで、値と記録を読むだけにする。集約のコマンドも中核のユースケースも呼ばない。記録しない。

use std::collections::HashSet;

use semantic_agent_schema_domain::{
    ChangeOp, ChangedPosition, Concrete, ContentHash, Failure, Judgment, OperationKind,
    OperationRecord, Path, Pointer, changed_positions, ids,
};
use serde_json::{Value, json};

use super::concrete_view;
use super::summary::{
    Counts, FollowerCounts, LatestJudgment, Material, PositionReport, WriteChange, follower_counts,
    summarize,
};
use crate::events::prompt::Loaded;
use crate::ports::{Commits, Documents, PageTemplates, Records, Schemas, Validator};
use crate::use_cases::rendering::{
    DesignSystem, Page, RenderInput, check_overlap, frame_style, load_design_system, output_path,
    read_instance, render_instance, write_all,
};

/// 書き出した確認の HTML 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewed {
    /// 確認した文書の path。
    pub path: Path,
    /// 書き出した HTML の path。
    pub out: Path,
    pub counts: Counts,
    /// 文書が Concrete のときの、従う文書の判定し直しの状況。
    pub followers: Option<FollowerCounts>,
}

impl Reviewed {
    pub(crate) fn to_json(&self) -> Value {
        let mut object = json!({
            "event": "reviewed",
            "path": self.path.as_str(),
            "out": self.out.as_str(),
            "counts": counts_json(self.counts),
        });
        if let (Some(map), Some(followers)) = (object.as_object_mut(), self.followers) {
            map.insert("followers".to_owned(), followers_json(followers));
        }
        object
    }
}

fn counts_json(counts: Counts) -> Value {
    json!({
        "changed": counts.changed,
        "unrecorded": counts.unrecorded,
        "violated": counts.violated,
        "unverified": counts.unverified,
        "notJudged": counts.not_judged,
        "needsRejudging": counts.needs_rejudging,
    })
}

fn followers_json(followers: FollowerCounts) -> Value {
    json!({"notRejudged": followers.not_rejudged, "relaxed": followers.relaxed})
}

/// 確認した 1 枚。
struct Reviewing {
    page: Page,
    reviewed: Reviewed,
}

/// 範囲の文書を、最後のコミットからの変更の確認の HTML にして書き出す。
/// 失敗は、見つけたものをすべて返す（1 つも書き出さない）。
///
/// 事前：Git のリポジトリの中で、文書が作成済みで、契約に従うデザインシステムが渡されている。
/// 成功：出力先に、文書をまるごと描いた HTML が書かれる。変わった位置ごとに、前 ・ 後 ・ 理由 ・ 操作の番号 ・
/// 直した violated ・ いまの判定と理由が並ぶ。記録の無い変更は「記録に無い」と示す。同じコミット ・ 記録 ・ ファイルからは、
/// 同じ HTML（バイト列）になる。まだコミットが無い ・ 文書が HEAD に無いときは、すべての位置を add として扱う。
/// 失敗：何も書かれない。文書も記録も変わらない。
pub fn review<D: Documents, V: Validator, S: Schemas, T: PageTemplates, R: Records, C: Commits>(
    documents: &mut D,
    validator: &V,
    schemas: &S,
    templates: &T,
    records: &R,
    commits: &C,
    input: &RenderInput,
) -> Result<Vec<Reviewed>, Vec<Failure>> {
    let design_system = load_design_system(&*documents, validator, &input.design_system)?;
    let (done, failures): (Vec<_>, Vec<_>) = input
        .paths
        .iter()
        .map(|path| {
            review_one(
                &*documents,
                validator,
                schemas,
                templates,
                records,
                commits,
                &design_system,
                path,
                &input.out,
            )
        })
        .partition(Result::is_ok);
    if !failures.is_empty() {
        return Err(failures
            .into_iter()
            .filter_map(Result::err)
            .flatten()
            .collect());
    }
    let (pages, reviewed): (Vec<Page>, Vec<Reviewed>) = done
        .into_iter()
        .filter_map(Result::ok)
        .map(|Reviewing { page, reviewed }| (page, reviewed))
        .unzip();
    check_overlap(input, &design_system, &pages).map_err(|failure| vec![failure])?;
    write_all(documents, &pages).map_err(|failure| vec![failure])?;
    Ok(reviewed)
}

#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
fn review_one<D: Documents, V: Validator, S: Schemas, T: PageTemplates, R: Records, C: Commits>(
    documents: &D,
    validator: &V,
    schemas: &S,
    templates: &T,
    records: &R,
    commits: &C,
    design_system: &DesignSystem,
    path: &Path,
    out: &Path,
) -> Result<Reviewing, Vec<Failure>> {
    let single = |failure: Failure| vec![failure];
    let instance = read_instance(documents, validator, schemas, path)?;
    let head = commits.head_content(path).map_err(single)?;
    let before = head
        .as_deref()
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
    let positions = changed_positions(before.as_ref(), &instance.value);
    let style = frame_style(design_system.tokens());
    // Concrete（Abstract に従う文書）は x-view を持たないので、製品が持つ表示（整形した JSON の行）で描く。
    let html = if instance.schema_id == ids::ABSTRACT {
        templates
            .render_concrete_view(&concrete_view::view_value(
                &instance.value,
                &positions,
                &style,
            ))
            .map_err(single)?
    } else {
        render_instance(
            documents,
            validator,
            schemas,
            templates,
            design_system,
            &instance,
            &changes_value(&positions),
        )?
    };
    let operations = records
        .list_operations(std::slice::from_ref(path), &[], None)
        .map_err(single)?;
    let concrete_hash = concrete_hash_of(schemas, &instance.schema_id).map_err(single)?;
    let document_hash = instance.document.hash().clone();
    let writes = write_changes(&operations);
    let latest = latest_judgments(records, path, &positions, &operations).map_err(single)?;
    let pool: Vec<Judgment> = operations
        .iter()
        .flat_map(|operation| operation.judgments.iter().cloned())
        .collect();
    let unjudged = unjudged_locations(&operations, &document_hash);
    let (reports, counts) = summarize(&Material {
        positions: &positions,
        now: &instance.value,
        writes: &writes,
        latest: &latest,
        pool: &pool,
        unjudged: unjudged.as_ref(),
        document_hash: &document_hash,
        concrete_hash: &concrete_hash,
    });
    let followers = followers_of(records, schemas, path, &instance.value).map_err(single)?;
    let review = review_value(
        path,
        before.is_some(),
        &html,
        &reports,
        counts,
        followers,
        &style,
    );
    let page_html = templates.render_review(&review).map_err(single)?;
    let target = output_path(out, path).map_err(single)?;
    Ok(Reviewing {
        page: Page {
            path: path.clone(),
            out: target.clone(),
            html: page_html,
        },
        reviewed: Reviewed {
            path: path.clone(),
            out: target,
            counts,
            followers,
        },
    })
}

fn op_text(op: ChangeOp) -> &'static str {
    match op {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    }
}

/// テンプレートに渡す、変わった位置の一覧。
fn changes_value(positions: &[ChangedPosition]) -> Value {
    Value::Array(
        positions
            .iter()
            .map(|position| {
                json!({"location": position.location.as_str(), "op": op_text(position.op)})
            })
            .collect(),
    )
}

/// 従う Concrete（スキーマ）のハッシュ。記録した操作が持つ Concrete のハッシュと同じ求め方。
fn concrete_hash_of<S: Schemas>(schemas: &S, schema_id: &str) -> Result<ContentHash, Failure> {
    let loaded = Loaded::load(schemas, schema_id)?;
    Ok(Concrete::new(loaded.root(), &loaded.definitions)?
        .digest()
        .clone())
}

/// 確定した書く操作の change を、新しい順に並べる（同じ操作の中では、後の change が先）。
fn write_changes(operations: &[OperationRecord]) -> Vec<WriteChange> {
    operations
        .iter()
        .filter(|operation| {
            matches!(
                operation.kind,
                OperationKind::Create | OperationKind::Update
            ) && operation.confirmed_at.is_some()
        })
        .flat_map(|operation| {
            operation.changes.iter().rev().map(|change| WriteChange {
                operation: operation.id.to_string(),
                change: change.clone(),
            })
        })
        .collect()
}

/// 変わった位置ごとの最新の判定と、その判定を最後に参照した操作が判定した時点のハッシュ。
fn latest_judgments<R: Records>(
    records: &R,
    path: &Path,
    positions: &[ChangedPosition],
    operations: &[OperationRecord],
) -> Result<Vec<LatestJudgment>, Failure> {
    let locations: Vec<Pointer> = positions
        .iter()
        .map(|position| position.location.clone())
        .collect();
    Ok(records
        .latest_judgments(path, &locations)?
        .into_iter()
        .map(|judgment| {
            let id = judgment.id();
            let origin = operations
                .iter()
                .find(|operation| {
                    operation.kind == OperationKind::Judge
                        && operation.judgments.iter().any(|found| found.id() == id)
                })
                .map(|operation| {
                    (
                        operation.document_hash.clone(),
                        operation.concrete_hash.clone(),
                    )
                });
            LatestJudgment { judgment, origin }
        })
        .collect())
}

/// いまの内容に対する、最も新しい検証か判定の操作が、判定を受け取っていない組の位置。そういう操作が無ければ `None`。
fn unjudged_locations(
    operations: &[OperationRecord],
    document_hash: &ContentHash,
) -> Option<HashSet<String>> {
    operations
        .iter()
        .find(|operation| {
            matches!(
                operation.kind,
                OperationKind::Validate | OperationKind::Judge
            ) && &operation.document_hash == document_hash
        })
        .map(|operation| {
            operation
                .unjudged
                .iter()
                .map(|pair| pair.instance_location().as_str().to_owned())
                .collect()
        })
}

/// 文書が Concrete のとき、従う文書の判定し直しの状況。Concrete でなければ `None`。
/// いまの Concrete のハッシュは、`schemas` から `$id` で引いて求める。
fn followers_of<R: Records, S: Schemas>(
    records: &R,
    schemas: &S,
    path: &Path,
    value: &Value,
) -> Result<Option<FollowerCounts>, Failure> {
    if value["$schema"].as_str() != Some(ids::ABSTRACT) {
        return Ok(None);
    }
    let Some(id) = value["$id"].as_str() else {
        return Ok(None);
    };
    let mut judged: Vec<OperationRecord> = records
        .list_operations(&[], &[], None)?
        .into_iter()
        .filter(|operation| {
            operation.kind == OperationKind::Judge
                && operation.schema_id == id
                && &operation.path != path
        })
        .collect();
    judged.reverse();
    let current = concrete_hash_of(schemas, id)?;
    Ok(Some(follower_counts(&judged, &current)))
}

/// 枠のテンプレートに渡す、確認の値。
fn review_value(
    path: &Path,
    has_base: bool,
    document_html: &str,
    reports: &[PositionReport],
    counts: Counts,
    followers: Option<FollowerCounts>,
    style: &Value,
) -> Value {
    let base = if has_base {
        "比べた基準：最後のコミット（HEAD）の内容"
    } else {
        "比べた基準：なし（まだコミットが無いか、この文書が HEAD に無い。すべての位置を add として扱う）"
    };
    json!({
        "path": path.as_str(),
        "base": base,
        "documentHtml": document_html,
        "counts": {
            "changed": counts.changed,
            "unrecorded": counts.unrecorded,
            "violated": counts.violated,
            "unverified": counts.unverified,
            "notJudged": counts.not_judged,
            "needsRejudging": counts.needs_rejudging,
        },
        "followers": followers.map(followers_json),
        "positions": reports.iter().map(position_value).collect::<Vec<Value>>(),
        "style": style,
    })
}

fn position_value(report: &PositionReport) -> Value {
    json!({
        "location": report.location.as_str(),
        "op": op_text(report.op),
        "before": report.before,
        "after": report.after,
        "reason": report.reason,
        "operation": report.operation,
        "fixed": report.fixed_reason.as_ref().map(|reason| json!({"reason": reason})),
        "judgment": report.judgment.as_ref().map(|shown| json!({
            "verdict": shown.verdict.as_str(),
            "by": shown.by,
            "reason": shown.reason,
        })),
        "marks": report.marks.iter().map(|mark| mark.label()).collect::<Vec<&str>>(),
    })
}
