use std::sync::Arc;

use crate::failure::{ErrorCode, Failure};
use crate::values::related_field::RelatedField;

/// 値オブジェクト Rule。具体スキーマ（Concrete）の x-prompt の rules の 1 件のうち、作法の確認と
/// 組の作成に要る部分（id と related_fields）だけを持つ。
/// 守る不変条件は 2 つ。id が空でないこと。例（bad ・ good）の related のキーが、すべて related_fields に在ること。
/// rule の id が Concrete の中で重ならないことは、複数の Rule を持つ Concrete が守る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    id: Arc<str>,
    related_fields: Vec<RelatedField>,
}

impl Rule {
    /// `example_related_keys` は、bad と good の全部の例の `related` のキー。
    /// id が空、またはキーが related_fields に無ければ、`convention_violation` の Failure を返す。
    pub fn new(
        id: &str,
        related_fields: Vec<RelatedField>,
        example_related_keys: &[&str],
    ) -> Result<Self, Failure> {
        if id.is_empty() {
            return Err(Failure::new(
                ErrorCode::ConventionViolation,
                "",
                "rule の id が空である".to_owned(),
                "rule に、空でない id を書く",
            ));
        }
        let missing: Vec<&str> = example_related_keys
            .iter()
            .copied()
            .filter(|key| !related_fields.iter().any(|field| field.as_str() == *key))
            .collect();
        if !missing.is_empty() {
            return Err(Failure::new(
                ErrorCode::ConventionViolation,
                id,
                format!("rule {id} の例の related のキー {missing:?} が、related_fields に無い"),
                "例の related のキーを related_fields の JSON Pointer に合わせるか、related_fields にそのキーを足す",
            ));
        }
        Ok(Self {
            id: Arc::from(id),
            related_fields,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// rule の id の共有の文字列。組が大量に同じ id を持つので、複製せずに共有する。
    pub(crate) fn shared_id(&self) -> &Arc<str> {
        &self.id
    }

    /// rule の判定に関わるほかの値の位置。
    pub fn related_fields(&self) -> &[RelatedField] {
        &self.related_fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表の 1 行。id ・ related_fields ・ 例の related のキー ・ 作れるか。
    type Case = (
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
        bool,
    );

    fn pointers(values: &[&str]) -> Vec<RelatedField> {
        values
            .iter()
            .map(|v| RelatedField::new(v).unwrap())
            .collect()
    }

    /// 表のうち、期待と食い違った行の説明。空なら表のとおり。
    fn mismatches(cases: &[Case]) -> Vec<String> {
        cases
            .iter()
            .filter_map(|(id, related, keys, accepted)| {
                let result = Rule::new(id, pointers(related), keys);
                let wrong = result.is_ok() != *accepted;
                let bad_code = result
                    .as_ref()
                    .err()
                    .is_some_and(|f| f.code() != ErrorCode::ConventionViolation);
                (wrong || bad_code).then(|| format!("{id} {related:?} {keys:?}"))
            })
            .collect()
    }

    #[test]
    fn 作法の違反の表() {
        let cases: [Case; 10] = [
            ("r", &[], &[], true),
            ("r", &["/start"], &["/start"], true),
            ("r", &["/start", "/end"], &["/end"], true),
            ("", &[], &[], false),
            ("r", &[], &["/start"], false),
            ("r", &["/start"], &["/end"], false),
            ("r", &["/start"], &["/start", "/end"], false),
            ("r", &["/a"], &["/a/b"], false),
            ("r", &["1/start"], &["1/start"], true),
            ("r", &["1/start"], &["/start"], false),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn 違反の_failure_は次にすることと_rule_の_id_を持つ() {
        let failure = Rule::new("r", pointers(&["/start"]), &["/end"]).unwrap_err();
        assert_eq!(failure.path(), "r");
        assert!(failure.message().contains("/end"));
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn 作ると_id_と_related_fields_を取り出せる() {
        let rule = Rule::new("r", pointers(&["/start"]), &[]).unwrap();
        assert_eq!(rule.id(), "r");
        assert_eq!(rule.related_fields(), pointers(&["/start"]).as_slice());
    }
}
