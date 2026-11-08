//! 文書の木を 1 回走査して、必要な位置の部分木の、正規化したバイト列を取り出せるようにする。
//!
//! 部分木の正規化したバイト列は、親の正規化したバイト列の連続した一部になる。
//! そこで、木を 1 回歩いて文書の正規化したバイト列を 1 本の列に書き、必要な位置のバイト範囲だけを覚える。
//! 位置ごとに部分木を歩き直さない。覚えるのは範囲だけで、部分木のコピーも、位置ごとのハッシュも持たない。

use std::collections::HashMap;
use std::fmt::Write as _;

use serde_json::Value;

use crate::support::canonical;
use crate::values::pointer::Pointer;

/// 必要な位置の部分木。位置は JSON Pointer の文字列で引く。
pub(crate) struct Subtrees<'a> {
    bytes: Vec<u8>,
    ranges: HashMap<&'a str, Option<(usize, usize)>>,
}

impl<'a> Subtrees<'a> {
    /// `root` を 1 回歩く。`wanted` の位置が文書に在れば、その部分木の範囲を覚える。`capacity` は、位置の数の見込み。
    pub(crate) fn collect(
        root: &Value,
        wanted: impl IntoIterator<Item = &'a Pointer>,
        capacity: usize,
    ) -> Self {
        let mut ranges: HashMap<&'a str, Option<(usize, usize)>> = HashMap::with_capacity(capacity);
        ranges.extend(wanted.into_iter().map(|p| (p.as_str(), None)));
        let mut bytes: Vec<u8> = Vec::new();
        let mut current = String::new();
        walk(root, &mut current, &mut bytes, &mut ranges);
        Self { bytes, ranges }
    }

    /// 位置の部分木の正規化したバイト列。文書にその位置が無ければ `None`。`collect` に渡さなかった位置も `None`。
    pub(crate) fn get(&self, pointer: &Pointer) -> Option<&[u8]> {
        let (start, end) = self.ranges.get(pointer.as_str()).copied().flatten()?;
        self.bytes.get(start..end)
    }
}

/// `node` を歩く。`current` は、`node` の位置の JSON Pointer。
fn walk(
    node: &Value,
    current: &mut String,
    bytes: &mut Vec<u8>,
    ranges: &mut HashMap<&str, Option<(usize, usize)>>,
) {
    let start = bytes.len();
    match node {
        Value::Object(map) => {
            bytes.push(b'{');
            for (index, (key, child)) in canonical::sorted_entries(map).into_iter().enumerate() {
                if index > 0 {
                    bytes.push(b',');
                }
                canonical::write_string(key, bytes);
                bytes.push(b':');
                let length = current.len();
                current.push('/');
                push_escaped(current, key);
                walk(child, current, bytes, ranges);
                current.truncate(length);
            }
            bytes.push(b'}');
        }
        Value::Array(items) => {
            bytes.push(b'[');
            for (index, child) in items.iter().enumerate() {
                if index > 0 {
                    bytes.push(b',');
                }
                let length = current.len();
                // String への書き込みは失敗しない。
                let _ = write!(current, "/{index}");
                walk(child, current, bytes, ranges);
                current.truncate(length);
            }
            bytes.push(b']');
        }
        scalar => canonical::write_scalar(scalar, bytes),
    }
    if let Some(slot) = ranges.get_mut(current.as_str()) {
        *slot = Some((start, bytes.len()));
    }
}

/// 参照トークンのエスケープ（`~` は `~0`、`/` は `~1`）。
fn push_escaped(out: &mut String, token: &str) {
    for c in token.chars() {
        match c {
            '~' => out.push_str("~0"),
            '/' => out.push_str("~1"),
            other => out.push(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pointer(text: &str) -> Pointer {
        Pointer::new(text).unwrap()
    }

    fn canonical_of(value: &Value) -> Vec<u8> {
        let mut bytes = Vec::new();
        canonical::write(value, &mut bytes);
        bytes
    }

    #[test]
    fn 位置の部分木は_部分木を単独で正規化したバイト列と同じ() {
        let root = json!({"a": {"y": 1, "x": [true, {"k": "v"}]}, "b": 2, "c/d": {"e~": 3}});
        let wanted = [
            pointer(""),
            pointer("/a"),
            pointer("/a/x/1"),
            pointer("/b"),
            pointer("/c~1d/e~0"),
        ];
        let subtrees = Subtrees::collect(&root, wanted.iter(), 8);
        let expected = [
            canonical_of(&root),
            canonical_of(&root["a"]),
            canonical_of(&root["a"]["x"][1]),
            canonical_of(&root["b"]),
            canonical_of(&root["c/d"]["e~"]),
        ];
        let wrong: Vec<String> = wanted
            .iter()
            .zip(&expected)
            .filter(|(p, bytes)| subtrees.get(p) != Some(bytes.as_slice()))
            .map(|(p, _)| p.to_string())
            .collect();
        assert_eq!(wrong, Vec::<String>::new());
    }

    #[test]
    fn 無い位置と不正な添字は_none() {
        let root = json!({"a": [1], "~/": 2});
        let wanted = [
            pointer("/z"),
            pointer("/a/1"),
            pointer("/a/01"),
            pointer("/a/0/x"),
            pointer("/~0~1"),
        ];
        let subtrees = Subtrees::collect(&root, wanted.iter(), 8);
        let found: Vec<bool> = wanted.iter().map(|p| subtrees.get(p).is_some()).collect();
        assert_eq!(found, [false, false, false, false, true]);
    }

    #[test]
    fn 渡さなかった位置は_none() {
        let root = json!({"a": 1});
        let wanted = [pointer("/a")];
        let subtrees = Subtrees::collect(&root, wanted.iter(), 8);
        assert_eq!(subtrees.get(&pointer("/b")), None);
    }
}
