//! Concrete（Abstract に従う文書）を、製品が持つ表示で描くための値。整形した JSON を行ごとに分け、
//! 行の位置（JSON Pointer）と、変わった位置の種類を添える。

use semantic_agent_schema_domain::{ChangeOp, ChangedPosition};
use serde_json::{Value, json};

/// 整形した JSON の 1 行。`pointer` は、その行が始まる値の位置。閉じる括弧の行は位置を持たない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    pub pointer: Option<String>,
    pub text: String,
}

fn child(at: &str, token: &str) -> String {
    format!("{at}/{}", token.replace('~', "~0").replace('/', "~1"))
}

/// 値を字下げ 2 で整形し、行ごとの位置を付ける。キーは名前の順。
pub(super) fn lines_of(value: &Value) -> Vec<Line> {
    let mut lines = Vec::new();
    walk(value, "", 0, None, false, &mut lines);
    lines
}

/// 子の（位置、値、キー）。
type Item<'a> = (String, &'a Value, Option<&'a str>);

fn walk(
    value: &Value,
    at: &str,
    depth: usize,
    key: Option<&str>,
    comma: bool,
    out: &mut Vec<Line>,
) {
    let pad = "  ".repeat(depth);
    let head = key.map_or_else(String::new, |key| format!("{}: ", Value::from(key)));
    let tail = if comma { "," } else { "" };
    let (open, close, items): (&str, &str, Vec<Item<'_>>) = match value {
        Value::Object(map) => (
            "{",
            "}",
            map.iter()
                .map(|(k, v)| (child(at, k), v, Some(k.as_str())))
                .collect(),
        ),
        Value::Array(list) => (
            "[",
            "]",
            list.iter()
                .enumerate()
                .map(|(i, v)| (child(at, &i.to_string()), v, None))
                .collect(),
        ),
        scalar => {
            out.push(Line {
                pointer: Some(at.to_owned()),
                text: format!("{pad}{head}{scalar}{tail}"),
            });
            return;
        }
    };
    if items.is_empty() {
        out.push(Line {
            pointer: Some(at.to_owned()),
            text: format!("{pad}{head}{open}{close}{tail}"),
        });
        return;
    }
    out.push(Line {
        pointer: Some(at.to_owned()),
        text: format!("{pad}{head}{open}"),
    });
    let last = items.len() - 1;
    for (index, (place, item, name)) in items.iter().enumerate() {
        walk(item, place, depth + 1, *name, index != last, out);
    }
    out.push(Line {
        pointer: None,
        text: format!("{pad}{close}{tail}"),
    });
}

fn op_text(op: ChangeOp) -> &'static str {
    match op {
        ChangeOp::Add => "add",
        ChangeOp::Remove => "remove",
        ChangeOp::Replace => "replace",
    }
}

/// テンプレートに渡す値。変わった位置の行には `op` を付ける（無ければ `null`）。
pub(super) fn view_value(value: &Value, positions: &[ChangedPosition], style: &Value) -> Value {
    let lines: Vec<Value> = lines_of(value)
        .into_iter()
        .map(|line| {
            let op = line.pointer.as_deref().and_then(|pointer| {
                positions
                    .iter()
                    .find(|position| position.location.as_str() == pointer)
                    .map(|position| op_text(position.op))
            });
            json!({"pointer": line.pointer, "text": line.text, "op": op})
        })
        .collect();
    json!({"lines": lines, "style": style})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(value: &Value) -> Vec<(Option<String>, String)> {
        lines_of(value)
            .into_iter()
            .map(|line| (line.pointer, line.text))
            .collect()
    }

    #[test]
    fn 入れ物は_字下げ_2_で行に分け_行の位置を付ける() {
        assert_eq!(
            shown(&json!({"a": 1, "b": [true]})),
            [
                (Some(String::new()), "{".to_owned()),
                (Some("/a".to_owned()), "  \"a\": 1,".to_owned()),
                (Some("/b".to_owned()), "  \"b\": [".to_owned()),
                (Some("/b/0".to_owned()), "    true".to_owned()),
                (None, "  ]".to_owned()),
                (None, "}".to_owned()),
            ]
        );
    }

    #[test]
    fn 空の入れ物は_1_行() {
        assert_eq!(
            shown(&json!({"a": {}})),
            [
                (Some(String::new()), "{".to_owned()),
                (Some("/a".to_owned()), "  \"a\": {}".to_owned()),
                (None, "}".to_owned()),
            ]
        );
    }
}
