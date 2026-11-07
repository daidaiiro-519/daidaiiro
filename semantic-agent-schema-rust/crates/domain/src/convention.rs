//! 作法（convention）の確認。具体スキーマ（Concrete）の rule の決まりを、書く前に確かめる。
//!
//! 範囲の決め（R4 の最小）。DESIGN-MODELING.md の「rule の id は重ならない」と「例の related のキーが
//! related_fields に在る」の 2 つだけを確かめる。rule の文面の形（rule ・ why ・ check が空でない など）は、
//! vocabulary.schema.json に照らすスキーマの検査が見るので、ここでは見ない。同じ責務を 2 か所に置かないため。
//! 具体スキーマでない文書（`$schema` が Abstract の `$id` でない JSON）は、確かめることが無いので、空で通る。

use serde_json::Value;

use crate::concrete::Concrete;
use crate::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::schema_definition::SchemaDefinition;

/// 作法を確かめ済みの文書。型の状態（typestate）で、作法の確認が済んだことを表す。
///
/// 作れるのは [`check`] だけである。作り関数 `Conformance::new` はこのモジュールの外から見えない。
/// 書く操作 [`Write`](crate::Write) は、これを要する。
///
/// 作法を確かめずに書く操作を作ろうとするコードは、コンパイルできない。
///
/// ```compile_fail
/// use semantic_agent_schema_domain::{ContentHash, Document, Path, Write};
///
/// let document = Document::new(Path::new("a.json").unwrap(), b"{}".to_vec());
/// // Conformance でなく Document を渡している
/// let _ = Write::new(document, ContentHash::of(b"{}"));
/// ```
///
/// `Conformance` を直接作ろうとするコードも、コンパイルできない。
///
/// ```compile_fail
/// use semantic_agent_schema_domain::{Conformance, Document, Path};
///
/// let document = Document::new(Path::new("a.json").unwrap(), b"{}".to_vec());
/// let _ = Conformance::new(document);
/// ```
///
/// 逆に、`check` を通せば書く操作を作れる。
///
/// ```
/// use semantic_agent_schema_domain::{ContentHash, Document, Path, Write, convention};
///
/// let document = Document::new(Path::new("a.json").unwrap(), b"{}".to_vec());
/// let conformance = convention::check(document, &[]).unwrap();
/// let write = Write::new(conformance, ContentHash::of(b"{}"));
/// assert_eq!(write.document().path().as_str(), "a.json");
/// ```
///
/// compile_fail の doc テストは補助の検査である。rustdoc の原文は
/// 「code failing with the current Rust release may work in a future release」と書く
/// （https://doc.rust-lang.org/rustdoc/documentation-tests.html）。将来の Rust でコンパイルが通るようになれば、
/// この試験は落ちる。また、コンパイルに失敗する理由は問わないので、別の理由（綴りの誤り）でも通る。
/// そのため、通る側の例（上の最後の例）を並べて、綴りの誤りを見つける。
#[derive(Debug)]
pub struct Conformance {
    document: Document,
}

impl Conformance {
    /// このモジュールの外からは呼べない。`pub` にすると、確認を通さずに作れてしまう。
    fn new(document: Document) -> Self {
        Self { document }
    }

    /// 作法を確かめた文書。
    pub fn document(&self) -> &Document {
        &self.document
    }

    pub(crate) fn into_document(self) -> Document {
        self.document
    }
}

/// 作法を確かめる。通れば、確かめ済みの印（[`Conformance`]）を、文書を持たせて返す。
///
/// 文書が具体スキーマなら、rule を読み、id の重なりと例の related のキーを確かめる。違反は
/// `convention_violation` の Failure（次にすることを持つ）で返す。具体スキーマでない文書は、空で通る。
/// 文書が JSON として読めなければ、`invalid_json` の Failure を返す。
///
/// `definitions` は、具体スキーマが参照する定義。渡した定義の rule も、id の重なりを確かめる。
pub fn check(document: Document, definitions: &[SchemaDefinition]) -> Result<Conformance, Failure> {
    let value: Value = serde_json::from_slice(document.content()).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            document.path().as_str(),
            format!("{} が JSON として読めない（{error}）", document.path()),
            "JSON の文法を直す",
        )
    })?;
    if Concrete::is_concrete(&value) {
        Concrete::new(&value, definitions)?;
    }
    Ok(Conformance::new(document))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::failure::ErrorCode;
    use crate::ids;
    use crate::path::Path;
    use crate::test_support::{concrete, rule};

    fn document(value: &Value) -> Document {
        Document::new(Path::new("a.json").unwrap(), value.to_string().into_bytes())
    }

    /// check の結果が `accepted` と食い違った行の説明。
    fn mismatches(cases: &[(&str, Value, bool)]) -> Vec<String> {
        cases
            .iter()
            .filter_map(|(name, value, accepted)| {
                let result = check(document(value), &[]);
                let wrong = result.is_ok() != *accepted;
                let bad_failure = result.as_ref().err().is_some_and(|f| {
                    f.code() != ErrorCode::ConventionViolation
                        || f.next_action().is_empty()
                        || f.message().is_empty()
                });
                (wrong || bad_failure).then(|| (*name).to_owned())
            })
            .collect()
    }

    #[test]
    fn 作法の確認の表() {
        let cases = [
            (
                "具体スキーマで違反なし",
                concrete("urn:test:c:v1", vec![rule("a", &["/k"], &["/k"])], vec![]),
                true,
            ),
            (
                "rule の id の重なり",
                concrete(
                    "urn:test:c:v1",
                    vec![rule("a", &[], &[])],
                    vec![rule("a", &[], &[])],
                ),
                false,
            ),
            (
                "例の related のキーが related_fields に無い",
                concrete("urn:test:c:v1", vec![rule("a", &["/k"], &["/z"])], vec![]),
                false,
            ),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn 具体スキーマでない文書は_違反に見える内容でも空で通る() {
        let dup = concrete(
            "urn:test:c:v1",
            vec![rule("a", &[], &[])],
            vec![rule("a", &[], &[])],
        );
        let mut not_concrete = dup.clone();
        not_concrete["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
        let cases = [
            ("通常の JSON", json!({"title": "memo"}), true),
            ("配列", json!([1, 2]), true),
            ("$schema が Abstract でない", not_concrete, true),
            (
                "Abstract の $id を持たない共有の定義",
                json!({"$id": "urn:x", "$schema": ids::VOCABULARY}),
                true,
            ),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn 通ると_確かめた文書を取り出せる() {
        let value = concrete("urn:test:c:v1", vec![], vec![]);
        let conformance = check(document(&value), &[]).unwrap();
        assert_eq!(conformance.document(), &document(&value));
    }

    #[test]
    fn json_として読めない文書は_invalid_json() {
        let doc = Document::new(Path::new("a.json").unwrap(), b"{".to_vec());
        let failure = check(doc, &[]).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::InvalidJson);
        assert_eq!(failure.path(), "a.json");
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn 参照先の定義の_rule_と重なれば拒否する() {
        let shared =
            json!({"$id": "urn:test:shared:v1", "x-prompt": {"rules": [rule("a", &[], &[])]}});
        let value = concrete("urn:test:c:v1", vec![rule("a", &[], &[])], vec![]);
        let definitions = [SchemaDefinition::new(
            "urn:test:shared:v1".to_owned(),
            shared.to_string(),
        )];
        let failure = check(document(&value), &definitions).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ConventionViolation);
    }
}
