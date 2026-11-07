//! JSON の正規化。同じ意味の JSON が、字下げ ・ 空白 ・ キーの並びに依らず同じバイト列になる。
//!
//! 決め：空白なし。オブジェクトのキーはバイト列の昇順。文字列の記法は `"` ・ `\` ・ 制御文字だけを
//! エスケープする。数値は serde_json の表記のまま（`1` と `1.0` は別の値として扱う）。

use serde_json::{Map, Value};

/// `value` の正規化したバイト列を `out` に足す。
pub(crate) fn write(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Object(map) => {
            out.push(b'{');
            for (index, (key, child)) in sorted_entries(map).into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write(child, out);
            }
            out.push(b'}');
        }
        Value::Array(items) => {
            out.push(b'[');
            for (index, child) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write(child, out);
            }
            out.push(b']');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// オブジェクトの項目を、キーの昇順で返す。
/// serde_json の Map は、`preserve_order` が有効でなければ昇順だが、有効になっても同じ結果にするため、昇順を自分で保つ。
pub(crate) fn sorted_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    sorted(map.iter().collect())
}

/// 項目をキーの昇順に並べる。すでに昇順なら並べ替えない。
fn sorted<'a>(mut entries: Vec<(&'a String, &'a Value)>) -> Vec<(&'a String, &'a Value)> {
    if !entries.is_sorted_by(|a, b| a.0 <= b.0) {
        entries.sort_by(|a, b| a.0.cmp(b.0));
    }
    entries
}

/// 文字列 ・ 数値 ・ 真偽 ・ null を足す。配列とオブジェクトは `write` が扱う。
pub(crate) fn write_scalar(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::String(text) => write_string(text, out),
        Value::Number(number) => out.extend_from_slice(number.to_string().as_bytes()),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Null => out.extend_from_slice(b"null"),
        Value::Array(_) | Value::Object(_) => write(value, out),
    }
}

pub(crate) fn write_string(text: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    let mut run_start = 0;
    for (index, byte) in text.bytes().enumerate() {
        let escape: Option<&[u8]> = match byte {
            b'"' => Some(b"\\\""),
            b'\\' => Some(b"\\\\"),
            b'\n' => Some(b"\\n"),
            b'\r' => Some(b"\\r"),
            b'\t' => Some(b"\\t"),
            0x00..=0x1f => None,
            _ => continue,
        };
        out.extend_from_slice(&text.as_bytes()[run_start..index]);
        match escape {
            Some(bytes) => out.extend_from_slice(bytes),
            None => out.extend_from_slice(format!("\\u{byte:04x}").as_bytes()),
        }
        run_start = index + 1;
    }
    out.extend_from_slice(&text.as_bytes()[run_start..]);
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn canonical(value: &Value) -> String {
        let mut out = Vec::new();
        write(value, &mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn 空白と字下げとキーの並びに依らず_同じ表記になる() {
        let a: Value =
            serde_json::from_str(r#"{"b": [1, 2], "a": {"y": null, "x": true}}"#).unwrap();
        let b: Value =
            serde_json::from_str("{\n  \"a\": {\"x\": true,\n \"y\": null},\n  \"b\": [1,2]\n}")
                .unwrap();
        assert_eq!(canonical(&a), r#"{"a":{"x":true,"y":null},"b":[1,2]}"#);
        assert_eq!(canonical(&a), canonical(&b));
    }

    #[test]
    fn 文字列は引用符と制御文字だけをエスケープする() {
        let value = json!("a\"b\\c\nd\u{1}é");
        assert_eq!(canonical(&value), "\"a\\\"b\\\\c\\nd\\u0001é\"");
    }

    #[test]
    fn 項目が昇順でない並びで渡されても_キーの昇順に並べる() {
        let (b, a, c) = ("b".to_owned(), "a".to_owned(), "c".to_owned());
        let value = json!(null);
        let keys: Vec<&str> = sorted(vec![(&b, &value), (&c, &value), (&a, &value)])
            .into_iter()
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(keys, ["a", "b", "c"]);
    }

    #[test]
    fn 配列の並びは保つ() {
        assert_ne!(canonical(&json!([1, 2])), canonical(&json!([2, 1])));
    }
}
