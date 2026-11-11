//! 差分の適用（Patcher ポートの実装）。JSON Patch（RFC 6902）の add ・ remove ・ replace ・ move ・ copy ・ test。
//!
//! 外部の crate は使わない。操作ごとに、位置ごとの変更の 1 件（Change）を返す必要があり、
//! RFC 6902 の 6 操作は serde_json の値の上で短く書けるため。
//! 値を変える操作（add ・ remove ・ replace ・ move ・ copy）は、その操作の理由（`reason`）を持つ。
//! move は remove と add の 2 件の change になり、どちらにも同じ理由が付く。test は値を変えないので理由を見ない。
//! 差分は先頭から順に当てる。途中で失敗したら、部分的に当てた結果を返さない。
//! 当てたあとの内容は、字下げ 2 文字の JSON と末尾の改行。オブジェクトのキーは辞書順になる（serde_json の既定）。

use semantic_agent_schema_application::ports::{Patched, Patcher};
use semantic_agent_schema_domain::{Change, ErrorCode, Failure, Pointer, Reason};
use serde_json::{Map, Value};

/// JSON Patch を当てる Patcher。
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonPatcher;

impl Patcher for JsonPatcher {
    fn apply(&self, content: &[u8], patch: &str) -> Result<Patched, Failure> {
        let mut document: Value = serde_json::from_slice(content).map_err(|error| {
            not_applicable(
                None,
                format!("差分を当てる文書が JSON として読めない（{error}）"),
            )
        })?;
        let operations: Value = serde_json::from_str(patch).map_err(|error| {
            Failure::new(
                ErrorCode::InvalidJson,
                "",
                format!("--patch が JSON として読めない（{error}）"),
                "渡した文字列を JSON として正しい形に直して、同じコマンドをもう一度実行する",
            )
        })?;
        let Value::Array(operations) = operations else {
            return Err(not_applicable(
                None,
                "JSON Patch は、操作の配列でなければならない".to_owned(),
            ));
        };
        let mut changes = Vec::new();
        for operation in &operations {
            apply_one(&mut document, operation, &mut changes)?;
        }
        let mut text = serde_json::to_string_pretty(&document).map_err(|error| {
            not_applicable(None, format!("当てた結果を JSON にできない（{error}）"))
        })?;
        text.push('\n');
        Ok(Patched {
            content: text.into_bytes(),
            changes,
        })
    }
}

fn not_applicable(location: Option<Pointer>, message: String) -> Failure {
    let failure = Failure::new(
        ErrorCode::PatchNotApplicable,
        "",
        message,
        "文書を読み直し、差分の path ・ from ・ test の値を、いまの文書に在る位置と値に直して、同じコマンドをもう一度実行する",
    );
    match location {
        Some(location) => failure.with_instance_location(location),
        None => failure,
    }
}

/// 位置を指す文字列を、エスケープを戻した要素の並びにする。RFC 6901 の形でなければ `pointer_malformed`。
fn tokens(path: &str) -> Result<Vec<String>, Failure> {
    Pointer::new(path)?;
    Ok(path
        .split('/')
        .skip(1)
        .map(|element| element.replace("~1", "/").replace("~0", "~"))
        .collect())
}

/// 要素の並びを位置に戻す。
fn pointer_of(tokens: &[String]) -> Result<Pointer, Failure> {
    let text: String = tokens
        .iter()
        .map(|token| format!("/{}", token.replace('~', "~0").replace('/', "~1")))
        .collect();
    Pointer::new(&text)
}

/// 配列の添字。数字だけで、先頭が 0 の複数桁は認めない（RFC 6901）。
fn index_of(token: &str) -> Option<usize> {
    let plain = token.bytes().all(|byte| byte.is_ascii_digit())
        && !token.is_empty()
        && (token == "0" || !token.starts_with('0'));
    plain.then(|| token.parse().ok()).flatten()
}

fn lookup<'a>(document: &'a Value, tokens: &[String]) -> Option<&'a Value> {
    tokens
        .iter()
        .try_fold(document, |current, token| match current {
            Value::Object(map) => map.get(token),
            Value::Array(items) => index_of(token).and_then(|index| items.get(index)),
            _ => None,
        })
}

fn lookup_mut<'a>(document: &'a mut Value, tokens: &[String]) -> Option<&'a mut Value> {
    tokens
        .iter()
        .try_fold(document, |current, token| match current {
            Value::Object(map) => map.get_mut(token),
            Value::Array(items) => index_of(token).and_then(|index| items.get_mut(index)),
            _ => None,
        })
}

fn text(member: &str, operation: &Map<String, Value>) -> Result<String, Failure> {
    match operation.get(member) {
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(not_applicable(
            None,
            format!("操作に、文字列の {member} が無い"),
        )),
    }
}

/// 値を変える操作の理由。文字列の `reason` が無ければ、当てられない。空かどうかは見ない（入口のスキーマが断る）。
fn reason_of(operation: &Map<String, Value>) -> Result<Reason, Failure> {
    text("reason", operation).map(Reason::new)
}

fn value_of(operation: &Map<String, Value>) -> Result<Value, Failure> {
    operation
        .get("value")
        .cloned()
        .ok_or_else(|| not_applicable(None, "操作に value が無い".to_owned()))
}

fn missing(path: &str, what: &str) -> Failure {
    not_applicable(
        Pointer::new(path).ok(),
        format!("{what} {path} が文書に無い"),
    )
}

/// 操作 1 件を当てる。
fn apply_one(
    document: &mut Value,
    operation: &Value,
    changes: &mut Vec<Change>,
) -> Result<(), Failure> {
    let Value::Object(operation) = operation else {
        return Err(not_applicable(
            None,
            "操作が JSON のオブジェクトでない".to_owned(),
        ));
    };
    let name = text("op", operation)?;
    let path = text("path", operation)?;
    let target = tokens(&path)?;
    match name.as_str() {
        "add" => {
            let reason = reason_of(operation)?;
            let change = add_at(document, &path, &target, value_of(operation)?, &reason)?;
            changes.push(change);
        }
        "remove" => {
            let reason = reason_of(operation)?;
            let removed = remove_at(document, &path, &target)?;
            changes.push(Change::remove(
                pointer_of(&target)?,
                removed.to_string(),
                reason,
            ));
        }
        "replace" => {
            let reason = reason_of(operation)?;
            let value = value_of(operation)?;
            let slot =
                lookup_mut(document, &target).ok_or_else(|| missing(&path, "置き換える位置"))?;
            let before = std::mem::replace(slot, value.clone());
            changes.push(Change::replace(
                pointer_of(&target)?,
                before.to_string(),
                value.to_string(),
                reason,
            ));
        }
        "move" => {
            let reason = reason_of(operation)?;
            let from = text("from", operation)?;
            let source = tokens(&from)?;
            if target.len() > source.len() && target.starts_with(&source) {
                return Err(not_applicable(
                    Pointer::new(&path).ok(),
                    format!("{from} を、その中の {path} へ移せない"),
                ));
            }
            let removed = remove_at(document, &from, &source)?;
            changes.push(Change::remove(
                pointer_of(&source)?,
                removed.to_string(),
                reason.clone(),
            ));
            let change = add_at(document, &path, &target, removed, &reason)?;
            changes.push(change);
        }
        "copy" => {
            let reason = reason_of(operation)?;
            let from = text("from", operation)?;
            let source = tokens(&from)?;
            let copied = lookup(document, &source)
                .ok_or_else(|| missing(&from, "写す元の位置"))?
                .clone();
            let change = add_at(document, &path, &target, copied, &reason)?;
            changes.push(change);
        }
        "test" => {
            let expected = value_of(operation)?;
            let actual = lookup(document, &target).ok_or_else(|| missing(&path, "確かめる位置"))?;
            if !equal(actual, &expected) {
                return Err(not_applicable(
                    Pointer::new(&path).ok(),
                    format!("{path} の値 {actual} が、test の値 {expected} と等しくない"),
                ));
            }
        }
        other => {
            return Err(not_applicable(
                None,
                format!(
                    "op の値 {other:?} は、add ・ remove ・ replace ・ move ・ copy ・ test のどれでもない"
                ),
            ));
        }
    }
    Ok(())
}

/// `target` に値を足す。オブジェクトに在る名前なら置き換え、配列なら挿入する（`-` は末尾）。
fn add_at(
    document: &mut Value,
    path: &str,
    target: &[String],
    value: Value,
    reason: &Reason,
) -> Result<Change, Failure> {
    let after = value.to_string();
    let Some((last, parent_tokens)) = target.split_last() else {
        let before = std::mem::replace(document, value);
        return Ok(Change::replace(
            pointer_of(target)?,
            before.to_string(),
            after,
            reason.clone(),
        ));
    };
    let parent = lookup_mut(document, parent_tokens).ok_or_else(|| {
        not_applicable(
            Pointer::new(path).ok(),
            format!("{path} を足す先の親が文書に無い"),
        )
    })?;
    match parent {
        Value::Object(map) => match map.insert(last.clone(), value) {
            Some(before) => Ok(Change::replace(
                pointer_of(target)?,
                before.to_string(),
                after,
                reason.clone(),
            )),
            None => Ok(Change::add(pointer_of(target)?, after, reason.clone())),
        },
        Value::Array(items) => {
            let index = if last == "-" {
                items.len()
            } else {
                index_of(last)
                    .filter(|index| *index <= items.len())
                    .ok_or_else(|| {
                        not_applicable(
                            Pointer::new(path).ok(),
                            format!("{path} の添字が、配列の要素数 {} を超えている", items.len()),
                        )
                    })?
            };
            items.insert(index, value);
            let mut resolved = parent_tokens.to_vec();
            resolved.push(index.to_string());
            Ok(Change::add(pointer_of(&resolved)?, after, reason.clone()))
        }
        _ => Err(not_applicable(
            Pointer::new(path).ok(),
            format!("{path} を足す先の親が、オブジェクトでも配列でもない"),
        )),
    }
}

/// `target` の値を取り除いて返す。無ければ失敗。
fn remove_at(document: &mut Value, path: &str, target: &[String]) -> Result<Value, Failure> {
    let Some((last, parent_tokens)) = target.split_last() else {
        return Err(not_applicable(
            Pointer::new(path).ok(),
            "文書の根は取り除けない".to_owned(),
        ));
    };
    let removed = match lookup_mut(document, parent_tokens) {
        Some(Value::Object(map)) => map.remove(last),
        Some(Value::Array(items)) => index_of(last)
            .filter(|index| *index < items.len())
            .map(|index| items.remove(index)),
        _ => None,
    };
    removed.ok_or_else(|| missing(path, "取り除く位置"))
}

/// RFC 6902 の test の等しさ。型が同じで、数は数値として等しく、オブジェクトはキーの並びに依らない。
fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => match (a.as_i64(), b.as_i64()) {
            (Some(a), Some(b)) => a == b,
            _ => match (a.as_u64(), b.as_u64()) {
                (Some(a), Some(b)) => a == b,
                _ => a.as_f64() == b.as_f64(),
            },
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| equal(a, b)))
        }
        (a, b) => a == b,
    }
}
