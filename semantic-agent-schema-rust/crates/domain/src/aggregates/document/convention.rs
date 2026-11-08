//! 作法（convention）の確認。具体スキーマ（Concrete）の rule の決まりを、書く前に確かめる。
//!
//! 確かめるのは、`$schema` の const が自分の `$id` と同じこと、rule の id が重ならないこと、例の related のキーが
//! related_fields に在ることの 3 つ。rule の文面の形（rule ・ why ・ check が空でない など）は、
//! vocabulary.schema.json に照らすスキーマの検査が見るので、ここでは見ない。同じ責務を 2 か所に置かないため。
//! 具体スキーマでない文書（`$schema` が Abstract の `$id` でない JSON）は、確かめることが無いので、空で通る。

use serde_json::Value;

use crate::aggregates::document::document::Document;
use crate::aggregates::validation::violation::Violation;
use crate::failure::{ErrorCode, Failure};
use crate::values::concrete::{Concrete, Problem, rule_problems};
use crate::values::pointer::Pointer;
use crate::values::schema_definition::SchemaDefinition;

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
/// 文書が具体スキーマなら、`$schema` の const ・ rule の id の重なり ・ 例の related のキーを確かめる。違反は
/// `convention_violation` の Failure（値の位置と、次にすることを持つ）で返す。具体スキーマでない文書は、空で通る。
/// 文書が JSON として読めなければ、`invalid_json` の Failure を返す。
///
/// `definitions` は、具体スキーマが参照する定義。渡した定義の rule も、id の重なりを確かめる。
pub fn check(document: Document, definitions: &[SchemaDefinition]) -> Result<Conformance, Failure> {
    match problems(&document, definitions)?.into_iter().next() {
        Some(problem) => Err(problem.into_failure()),
        None => Ok(Conformance::new(document)),
    }
}

/// 既に在る文書の作法の違反を、すべて返す。値の位置は文書の中の位置で、keyword location は `convention`。
/// 具体スキーマでない文書は、違反が無い。文書が JSON として読めなければ `invalid_json` の Failure を返す。
pub fn violations(
    document: &Document,
    definitions: &[SchemaDefinition],
) -> Result<Vec<Violation>, Failure> {
    Ok(problems(document, definitions)?
        .into_iter()
        .map(|problem| {
            Violation::new(
                problem.pointer().clone(),
                CONVENTION_RULE.to_owned(),
                problem.message().to_owned(),
            )
        })
        .collect())
}

/// 作法の違反の rule 名。検証の結果では、keyword location の代わりに rule として出る。
pub const CONVENTION_RULE: &str = "convention";

fn problems(
    document: &Document,
    definitions: &[SchemaDefinition],
) -> Result<Vec<Problem>, Failure> {
    let value: Value = serde_json::from_slice(document.content()).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            document.path().as_str(),
            format!("{} が JSON として読めない（{error}）", document.path()),
            "JSON の文法を直す",
        )
    })?;
    if !Concrete::is_concrete(&value) {
        return Ok(Vec::new());
    }
    let mut found: Vec<Problem> = schema_const_problem(&value).into_iter().collect();
    found.extend(rule_problems(&value, definitions)?);
    Ok(found)
}

/// 具体スキーマの `properties.$schema.const` が、自分の `$id` と違うときの違反。
/// const が無い ・ 文字列でない場合は、Abstract に照らすスキーマの検査が見るので、ここでは見ない。
fn schema_const_problem(root: &Value) -> Option<Problem> {
    let id = root.get("$id").and_then(Value::as_str)?;
    let constant = root.pointer("/properties/$schema/const")?.as_str()?;
    (constant != id).then(|| {
        Problem::new(
            Pointer::from_tokens(["properties", "$schema", "const"]),
            "$schema",
            format!("properties.$schema.const {constant:?} が、自分の $id {id:?} と違う"),
            "properties.$schema.const を、この具体スキーマの $id と同じ値にする",
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::failure::ErrorCode;
    use crate::support::ids;
    use crate::support::test_support::{concrete, rule};
    use crate::values::path::Path;
    use crate::values::pointer::Pointer;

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

    /// 自分の `$id` と違う const を `properties.$schema.const` に持つ具体スキーマ。
    fn with_schema_const(constant: &str) -> Value {
        let mut value = concrete("urn:test:c:v1", vec![], vec![]);
        value["properties"]["$schema"] = json!({"const": constant});
        value
    }

    #[test]
    fn schema_の_const_が自分の_id_と違えば_その位置つきで拒否する() {
        let failure = check(document(&with_schema_const("urn:test:other:v1")), &[]).unwrap_err();
        assert_eq!(
            (
                failure.code(),
                failure.instance_location().map(Pointer::as_str)
            ),
            (
                ErrorCode::ConventionViolation,
                Some("/properties/$schema/const")
            )
        );
    }

    #[test]
    fn schema_の_const_が自分の_id_と同じなら通る() {
        assert!(check(document(&with_schema_const("urn:test:c:v1")), &[]).is_ok());
    }

    #[test]
    fn 違反はすべて_rule_convention_の違反として_見つけた順に返る() {
        let mut value = concrete(
            "urn:test:c:v1",
            vec![rule("a", &["/k"], &["/z"])],
            vec![rule("a", &[], &[])],
        );
        value["properties"]["$schema"] = json!({"const": "urn:test:other:v1"});
        let found: Vec<(String, String)> = violations(&document(&value), &[])
            .unwrap()
            .iter()
            .map(|v| {
                (
                    v.instance_location().as_str().to_owned(),
                    v.keyword_location().to_owned(),
                )
            })
            .collect();
        let convention = CONVENTION_RULE.to_owned();
        assert_eq!(
            found,
            vec![
                ("/properties/$schema/const".to_owned(), convention.clone()),
                (
                    "/x-prompt/rules/0/related_fields".to_owned(),
                    convention.clone()
                ),
                ("/properties/p/x-prompt/rules/0/id".to_owned(), convention),
            ]
        );
    }

    #[test]
    fn 具体スキーマでない文書には_違反が無い() {
        let value = json!({"title": "memo"});
        assert_eq!(violations(&document(&value), &[]).unwrap(), vec![]);
    }
}
