use std::fmt;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::failure::{ErrorCode, Failure};
use crate::values::change::Change;
use crate::values::hash::ContentHash;
use crate::values::path::Path;
use crate::values::pointer::Pointer;
use crate::values::reason::Reason;

/// 集約 Document。path で決まる1つの JSON ドキュメントの内容と、その内容のハッシュ。
/// 守る不変条件は、ハッシュが常に内容から決まった値であること。
/// 内容の置き換えは、期待するハッシュが現在のハッシュと同じときだけ成り立つ（楽観ロック）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    path: Path,
    content: Vec<u8>,
    hash: ContentHash,
    parsed: Parsed,
}

/// 内容を JSON の値に読んだ結果の覚え。内容から決まるので、Document の同一性には含めない。
/// 1 回の操作の中で、検査 ・ 作法の確認 ・ 判定の対象の作成が、大きい文書を何度も読み直さないためにある。
/// 値の木は内容の 10 倍ほどのメモリを使うので、要らなくなった所で手放せる（`release_json`）。
#[derive(Default)]
struct Parsed(Mutex<Option<Result<Arc<Value>, String>>>);

impl Clone for Parsed {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for Parsed {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Parsed {}

impl fmt::Debug for Parsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Parsed")
    }
}

impl Document {
    /// 内容からハッシュを求めて作る。
    pub fn new(path: Path, content: Vec<u8>) -> Self {
        let hash = ContentHash::of(&content);
        Self {
            path,
            content,
            hash,
            parsed: Parsed::default(),
        }
    }

    /// 内容を JSON の値として返す。覚えがあればそれを、無ければ読んで覚える。
    /// JSON として読めなければ `invalid_json` の Failure を返す。
    pub fn json(&self) -> Result<Arc<Value>, Failure> {
        let mut cache = self
            .parsed
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .get_or_insert_with(|| {
                serde_json::from_slice(&self.content)
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            })
            .clone()
            .map_err(|error| {
                Failure::new(
                    ErrorCode::InvalidJson,
                    self.path.as_str(),
                    format!("{} が JSON として読めない（{error}）", self.path),
                    "JSON の文法を直す",
                )
            })
    }

    /// `json` が覚えた値の木を手放す。次に `json` を呼ぶと、また読む。手放した木を借りている呼び出し側の値は、そのまま使える。
    pub fn release_json(&self) {
        let mut cache = self
            .parsed
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if matches!(*cache, Some(Ok(_))) {
            *cache = None;
        }
    }

    /// `expected` が現在のハッシュと同じか確かめる。違えば `hash_mismatch` の Failure を返す。
    /// 内容を読み込んだあとに、呼び出し側が最後に読んだ内容から変わっていないことの確認に使う。
    pub fn verify_hash(&self, expected: &ContentHash) -> Result<(), Failure> {
        if *expected != self.hash {
            return Err(Failure::new(
                ErrorCode::HashMismatch,
                self.path.as_str(),
                format!(
                    "{} の内容が読んだときから変わった（期待 {expected}、現在 {}）",
                    self.path, self.hash
                ),
                "ドキュメントを読み直し、現在のハッシュを期待値にして再度置き換える",
            ));
        }
        Ok(())
    }

    /// 内容を置き換えた Document を返す。`expected` が現在のハッシュと違えば `hash_mismatch` の Failure を返し、
    /// この Document は変えない。
    pub fn replace_content(
        &self,
        expected: &ContentHash,
        content: Vec<u8>,
    ) -> Result<Self, Failure> {
        self.verify_hash(expected)?;
        Ok(Self::new(self.path.clone(), content))
    }

    /// 作成の change。ルートを含むすべての instance location を add で出し、どれにも作成の理由を付ける。
    /// 位置は、親が子より先で、オブジェクトのキーは辞書順に並ぶ。JSON として読めなければ `invalid_json`。
    pub fn creation_changes(&self, reason: &Reason) -> Result<Vec<Change>, Failure> {
        let root = self.json()?;
        let mut changes = Vec::new();
        // (位置の文字列, 値)。子は逆順に積み、先頭の子から取り出す。
        let mut pending: Vec<(String, &Value)> = vec![(String::new(), &*root)];
        while let Some((location, value)) = pending.pop() {
            changes.push(Change::add(
                Pointer::new(&location)?,
                value.to_string(),
                reason.clone(),
            ));
            match value {
                Value::Object(members) => {
                    for (key, child) in members.iter().rev() {
                        let token = key.replace('~', "~0").replace('/', "~1");
                        pending.push((format!("{location}/{token}"), child));
                    }
                }
                Value::Array(items) => {
                    for (index, child) in items.iter().enumerate().rev() {
                        pending.push((format!("{location}/{index}"), child));
                    }
                }
                _ => {}
            }
        }
        Ok(changes)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn content(&self) -> &[u8] {
        &self.content
    }

    pub fn hash(&self) -> &ContentHash {
        &self.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::change::ChangeOp;

    fn document(content: &[u8]) -> Document {
        Document::new(Path::new("a.json").unwrap(), content.to_vec())
    }

    #[test]
    fn 作ると_ハッシュは内容から決まる() {
        let doc = document(b"{}");
        assert_eq!(doc.hash(), &ContentHash::of(b"{}"));
        assert_eq!(doc.content(), b"{}");
        assert_eq!(doc.path().as_str(), "a.json");
    }

    #[test]
    fn 期待するハッシュが一致すれば置き換わり_ハッシュも更新される() {
        let doc = document(b"{}");
        let next = doc
            .replace_content(&ContentHash::of(b"{}"), b"{\"a\":1}".to_vec())
            .unwrap();
        assert_eq!(next.content(), b"{\"a\":1}");
        assert_eq!(next.hash(), &ContentHash::of(b"{\"a\":1}"));
        assert_eq!(next.path(), doc.path());
        assert_eq!(doc.content(), b"{}");
    }

    #[test]
    fn 期待するハッシュが違えば_hash_mismatch_で内容は変わらない() {
        let doc = document(b"{}");
        let stale = ContentHash::of(b"[]");
        let failure = doc
            .replace_content(&stale, b"{\"a\":1}".to_vec())
            .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::HashMismatch);
        assert_eq!(failure.path(), "a.json");
        assert_eq!(doc.content(), b"{}");
        assert_eq!(doc.hash(), &ContentHash::of(b"{}"));
    }

    #[test]
    fn json_は_最初に読んだ木を覚え_手放すと読み直す() {
        let doc = document(br#"{"a": [1, 2]}"#);
        let first = doc.json().unwrap();
        let again = doc.json().unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        doc.release_json();
        let reread = doc.json().unwrap();
        assert!(!Arc::ptr_eq(&first, &reread));
        // 手放す前に借りた木は、そのまま使える。
        assert_eq!(*first, *reread);
    }

    #[test]
    fn json_は_読めない内容なら_invalid_json_で_何度呼んでも同じ() {
        let doc = document(b"{");
        let first = doc.json().unwrap_err();
        let second = doc.json().unwrap_err();
        assert_eq!(first.code(), ErrorCode::InvalidJson);
        assert_eq!(first, second);
    }

    #[test]
    fn 覚えた木は_同一性にも_複製にも持ち越さない() {
        let doc = document(b"{}");
        let other = document(b"{}");
        doc.json().unwrap();
        assert_eq!(doc, other);
        let copy = doc.clone();
        assert!(!Arc::ptr_eq(&doc.json().unwrap(), &copy.json().unwrap()));
    }

    #[test]
    fn 作成の_change_は_ルートを含むすべての位置を_add_で_同じ理由つきで出す() {
        let doc = document(br#"{"a/b": [10, {"c": null}], "d": "x"}"#);
        let changes = doc.creation_changes(&Reason::new("作成する")).unwrap();
        let rows: Vec<(&str, ChangeOp, Option<&str>, &str)> = changes
            .iter()
            .map(|change| {
                (
                    change.instance_location().as_str(),
                    change.op(),
                    change.after(),
                    change.reason().as_str(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                (
                    "",
                    ChangeOp::Add,
                    Some(r#"{"a/b":[10,{"c":null}],"d":"x"}"#),
                    "作成する"
                ),
                (
                    "/a~1b",
                    ChangeOp::Add,
                    Some(r#"[10,{"c":null}]"#),
                    "作成する"
                ),
                ("/a~1b/0", ChangeOp::Add, Some("10"), "作成する"),
                ("/a~1b/1", ChangeOp::Add, Some(r#"{"c":null}"#), "作成する"),
                ("/a~1b/1/c", ChangeOp::Add, Some("null"), "作成する"),
                ("/d", ChangeOp::Add, Some(r#""x""#), "作成する"),
            ]
        );
    }

    #[test]
    fn 作成の_change_は_json_として読めない内容なら_invalid_json() {
        let failure = document(b"{")
            .creation_changes(&Reason::new("作成する"))
            .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::InvalidJson);
    }
}
