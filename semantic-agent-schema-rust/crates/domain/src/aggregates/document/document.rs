use crate::failure::{ErrorCode, Failure};
use crate::values::hash::ContentHash;
use crate::values::path::Path;

/// 集約 Document。path で決まる1つの JSON ドキュメントの内容と、その内容のハッシュ。
/// 守る不変条件は、ハッシュが常に内容から決まった値であること。
/// 内容の置き換えは、期待するハッシュが現在のハッシュと同じときだけ成り立つ（楽観ロック）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    path: Path,
    content: Vec<u8>,
    hash: ContentHash,
}

impl Document {
    /// 内容からハッシュを求めて作る。
    pub fn new(path: Path, content: Vec<u8>) -> Self {
        let hash = ContentHash::of(&content);
        Self {
            path,
            content,
            hash,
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
}
