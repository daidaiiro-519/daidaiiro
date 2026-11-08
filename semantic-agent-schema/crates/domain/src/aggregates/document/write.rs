use crate::aggregates::document::convention::Conformance;
use crate::aggregates::document::document::Document;
use crate::values::hash::ContentHash;

/// 書く操作。作法を確かめた文書と、呼び出し側が期待するハッシュ（いまのファイルの内容のハッシュ）を持つ。
/// 1 回の書き込みで変える文書は 1 つだけである。
///
/// 作るには [`Conformance`] を要する。作法の確認（[`convention::check`](crate::aggregates::document::convention::check)）を
/// 通っていない文書では、作れない（型の状態）。
#[derive(Debug)]
pub struct Write {
    document: Document,
    expected: ContentHash,
}

impl Write {
    pub fn new(conformance: Conformance, expected: ContentHash) -> Self {
        Self {
            document: conformance.into_document(),
            expected,
        }
    }

    /// 書く文書。作法は確かめ済み。
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 呼び出し側が期待する、いまのファイルのハッシュ。
    pub fn expected_hash(&self) -> &ContentHash {
        &self.expected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregates::document::convention;
    use crate::values::path::Path;

    #[test]
    fn 作法を確かめた文書から作ると_文書と期待するハッシュを取り出せる() {
        let document = Document::new(Path::new("a.json").unwrap(), b"{}".to_vec());
        let expected = ContentHash::of(b"[]");
        let conformance = convention::check(document.clone(), &[]).unwrap();
        let write = Write::new(conformance, expected.clone());
        assert_eq!(write.document(), &document);
        assert_eq!(write.expected_hash(), &expected);
    }
}
