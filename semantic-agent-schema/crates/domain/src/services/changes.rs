use std::collections::HashSet;

use serde_json::Value;

use crate::aggregates::document::document::Document;
use crate::failure::Failure;
use crate::values::concrete::{Concrete, RulePair};
use crate::values::hash::ContentHash;
use crate::values::record::JudgedBaseline;

/// 変更点。前回の意味的な検証（judge）で残した内容と値が違う instance location の集まり。
/// Concrete のハッシュが前回と違うとき、または前回の検証が無いときは、すべての instance location。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// すべての instance location が変更点なら `None`。
    only: Option<HashSet<String>>,
}

impl Changes {
    /// 変更点を求める。基準は直前の judge が残した内容で、機械的な検証（validate）は基準を動かさない
    /// （呼び出し側が、基準に judge の操作だけを渡す）。
    /// 基準が無い ・ Concrete のハッシュが違う ・ 基準の内容が JSON として読めないときは、すべて。
    /// 基準があれば、JSON Pointer ごとに値を比べ、違う instance location（追加 ・ 削除を含む）を集める。
    pub fn find(
        baseline: Option<&JudgedBaseline>,
        document: &Document,
        concrete_hash: &ContentHash,
    ) -> Result<Self, Failure> {
        let Some(baseline) = baseline else {
            return Ok(Self::all());
        };
        if baseline.operation.concrete_hash != *concrete_hash {
            return Ok(Self::all());
        }
        let Ok(before) = serde_json::from_slice::<Value>(&baseline.content) else {
            return Ok(Self::all());
        };
        let after = document.json()?;
        let mut changed = HashSet::new();
        collect(&before, &after, "", &mut changed);
        Ok(Self {
            only: Some(changed),
        })
    }

    fn all() -> Self {
        Self { only: None }
    }

    /// すべての instance location が変更点か。
    pub fn is_all(&self) -> bool {
        self.only.is_none()
    }

    /// `location` が変更点か。
    pub fn contains(&self, location: &str) -> bool {
        self.only
            .as_ref()
            .is_none_or(|changed| changed.contains(location))
    }

    /// 変更点の数。すべてのときは `None`。
    pub fn count(&self) -> Option<usize> {
        self.only.as_ref().map(HashSet::len)
    }

    /// 判定の依頼に入れる組を選ぶ。`unjudged` は、判定の無い組。
    /// 変更点を instance location か related_fields（相対 JSON Pointer を含む）に含む組を入れる。
    /// 前回の判定の組（rule と位置）に無かった組（分岐の切り替わりで新しく当たった組など）も入れる。
    /// ほかの組の判定は、前回から引き継ぐ。
    pub fn requested(
        &self,
        baseline: Option<&JudgedBaseline>,
        concrete: &Concrete,
        unjudged: &[RulePair],
    ) -> Vec<RulePair> {
        if self.is_all() {
            return unjudged.to_vec();
        }
        let rules = concrete.rules_by_id();
        let judged_before: HashSet<(&str, &str)> = baseline
            .map(|base| {
                base.operation
                    .judgments
                    .iter()
                    .map(|judgment| {
                        (
                            judgment.target().rule_id(),
                            judgment.target().instance_location().as_str(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        unjudged
            .iter()
            .filter(|pair| {
                let location = pair.instance_location();
                let related_changed = rules.get(pair.rule_id()).is_some_and(|rule| {
                    rule.related_fields().iter().any(|field| {
                        field
                            .resolve(location)
                            .is_some_and(|resolved| self.contains(resolved.as_str()))
                    })
                });
                self.contains(location.as_str())
                    || related_changed
                    || !judged_before.contains(&(pair.rule_id(), location.as_str()))
            })
            .cloned()
            .collect()
    }
}

/// `before` と `after` の、値が違う位置を集める。値が同じ部分木には下りない。
fn collect(before: &Value, after: &Value, at: &str, out: &mut HashSet<String>) {
    if before == after {
        return;
    }
    out.insert(at.to_owned());
    match (before, after) {
        (Value::Object(old), Value::Object(new)) => {
            for (key, old_value) in old {
                let place = child(at, key);
                match new.get(key) {
                    Some(new_value) => collect(old_value, new_value, &place, out),
                    None => mark_subtree(old_value, &place, out),
                }
            }
            for (key, new_value) in new.iter().filter(|(key, _)| !old.contains_key(*key)) {
                mark_subtree(new_value, &child(at, key), out);
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            for index in 0..old.len().max(new.len()) {
                let place = child(at, &index.to_string());
                match (old.get(index), new.get(index)) {
                    (Some(old_value), Some(new_value)) => {
                        collect(old_value, new_value, &place, out);
                    }
                    (Some(only), None) | (None, Some(only)) => mark_subtree(only, &place, out),
                    (None, None) => {}
                }
            }
        }
        // 種類が違う。片方にだけ在る子の位置も、すべて変更点にする。
        (old, new) => {
            mark_children(old, at, out);
            mark_children(new, at, out);
        }
    }
}

/// `value` とその子孫の位置を、すべて変更点にする。
fn mark_subtree(value: &Value, at: &str, out: &mut HashSet<String>) {
    out.insert(at.to_owned());
    mark_children(value, at, out);
}

fn mark_children(value: &Value, at: &str, out: &mut HashSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child_value) in map {
                mark_subtree(child_value, &child(at, key), out);
            }
        }
        Value::Array(list) => {
            for (index, child_value) in list.iter().enumerate() {
                mark_subtree(child_value, &child(at, &index.to_string()), out);
            }
        }
        _ => {}
    }
}

fn child(at: &str, token: &str) -> String {
    format!("{at}/{}", token.replace('~', "~0").replace('/', "~1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregates::operation::operation::{OperationId, OperationKind};
    use crate::support::test_support::{concrete, rule};
    use crate::values::path::Path;
    use crate::values::pointer::Pointer;
    use crate::values::record::{OperationRecord, Timestamp};

    const ID: &str = "urn:test:c:v1";

    fn pointer(text: &str) -> Pointer {
        Pointer::new(text).unwrap()
    }

    fn concrete_hash() -> ContentHash {
        ContentHash::of(b"concrete")
    }

    fn baseline(content: &str, hash: ContentHash) -> JudgedBaseline {
        JudgedBaseline {
            operation: OperationRecord {
                id: OperationId::new("judge:1").unwrap(),
                kind: OperationKind::Judge,
                path: Path::new("a.json").unwrap(),
                schema_id: ID.to_owned(),
                concrete_hash: hash,
                document_hash: ContentHash::of(content.as_bytes()),
                at: Timestamp(0),
                intent_hash: None,
                confirmed_at: None,
                changes: vec![],
                violations: vec![],
                judgments: vec![],
                unjudged: vec![],
            },
            content: content.as_bytes().to_vec(),
        }
    }

    fn doc(text: &str) -> Document {
        Document::new(Path::new("a.json").unwrap(), text.as_bytes().to_vec())
    }

    fn found(before: &str, after: &str) -> Changes {
        Changes::find(
            Some(&baseline(before, concrete_hash())),
            &doc(after),
            &concrete_hash(),
        )
        .unwrap()
    }

    fn sorted(changes: &Changes) -> Vec<String> {
        let mut list: Vec<String> = changes
            .only
            .as_ref()
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        list.sort();
        list
    }

    #[test]
    fn 値が変わった位置と_その親が変更点になる() {
        let changes = found(r#"{"a":{"b":1,"c":2}}"#, r#"{"a":{"b":9,"c":2}}"#);
        assert_eq!(sorted(&changes), ["", "/a", "/a/b"]);
    }

    #[test]
    fn 追加した位置は子孫もすべて変更点になる() {
        let changes = found(r#"{"a":1}"#, r#"{"a":1,"n":{"x":[7]}}"#);
        assert_eq!(sorted(&changes), ["", "/n", "/n/x", "/n/x/0"]);
    }

    #[test]
    fn 削除した位置は子孫もすべて変更点になる() {
        let changes = found(r#"{"a":1,"n":{"x":2}}"#, r#"{"a":1}"#);
        assert_eq!(sorted(&changes), ["", "/n", "/n/x"]);
    }

    #[test]
    fn 配列の要素の増減は_増減した添字が変更点になる() {
        let changes = found(r#"{"t":["a"]}"#, r#"{"t":["a","b"]}"#);
        assert_eq!(sorted(&changes), ["", "/t", "/t/1"]);
    }

    #[test]
    fn 値の種類が変わると_古い側の子孫も変更点になる() {
        let changes = found(r#"{"a":{"x":1}}"#, r#"{"a":"s"}"#);
        assert_eq!(sorted(&changes), ["", "/a", "/a/x"]);
    }

    #[test]
    fn 同じ内容なら_変更点は無い() {
        let changes = found(r#"{"a":1}"#, r#"{ "a" : 1 }"#);
        assert_eq!((sorted(&changes), changes.is_all()), (vec![], false));
    }

    #[test]
    fn 位置の文字列は_エスケープして数える() {
        let changes = found(r#"{"a/b":1}"#, r#"{"a/b":2}"#);
        assert_eq!(sorted(&changes), ["", "/a~1b"]);
    }

    #[test]
    fn 前回が無ければ_すべてが変更点() {
        let changes = Changes::find(None, &doc("{}"), &concrete_hash()).unwrap();
        assert!(changes.is_all() && changes.contains("/any"));
    }

    #[test]
    fn concrete_のハッシュが前回と違えば_すべてが変更点() {
        let before = baseline(r#"{"a":1}"#, ContentHash::of(b"older"));
        let changes = Changes::find(Some(&before), &doc(r#"{"a":1}"#), &concrete_hash()).unwrap();
        assert!(changes.is_all());
    }

    #[test]
    fn 前回の内容が_json_でなければ_すべてが変更点() {
        let before = baseline("not json", concrete_hash());
        let changes = Changes::find(Some(&before), &doc("{}"), &concrete_hash()).unwrap();
        assert!(changes.is_all());
    }

    fn schema() -> Concrete {
        let rules = vec![rule("r1", &["/start"], &[]), rule("r2", &["1/start"], &[])];
        Concrete::new(&concrete(ID, rules, vec![]), &[]).unwrap()
    }

    fn pair(rule_id: &str, location: &str) -> RulePair {
        RulePair::new(rule_id.to_owned(), pointer(location))
    }

    fn requested(
        changes: &Changes,
        before: Option<&JudgedBaseline>,
        pairs: &[RulePair],
    ) -> Vec<String> {
        changes
            .requested(before, &schema(), pairs)
            .iter()
            .map(|pair| format!("{}@{}", pair.rule_id(), pair.instance_location()))
            .collect()
    }

    #[test]
    fn 組の位置が変更点なら_判定の依頼に入る() {
        let base = baseline(r#"{"p":"x"}"#, concrete_hash());
        let changes = found(r#"{"p":"x"}"#, r#"{"p":"y"}"#);
        let pairs = [pair("r1", "/p")];
        assert_eq!(requested(&changes, Some(&base), &pairs), ["r1@/p"]);
    }

    #[test]
    fn 関連する欄が変更点なら_組の位置が同じでも判定の依頼に入る() {
        let text = r#"{"p":"x","start":1}"#;
        let changes = found(text, r#"{"p":"x","start":2}"#);
        let base = baseline(text, concrete_hash());
        let pairs = [pair("r1", "/p")];
        assert_eq!(requested(&changes, Some(&base), &pairs), ["r1@/p"]);
    }

    #[test]
    fn 相対の関連する欄が変更点なら_判定の依頼に入る() {
        let text = r#"{"p":"x","start":1}"#;
        let changes = found(text, r#"{"p":"x","start":2}"#);
        let base = baseline(text, concrete_hash());
        let pairs = [pair("r2", "/p")];
        assert_eq!(requested(&changes, Some(&base), &pairs), ["r2@/p"]);
    }

    #[test]
    fn 変更点に関わらず_前回判定した組は入れない() {
        let text = r#"{"p":"x","start":1,"other":1}"#;
        let changes = found(text, r#"{"p":"x","start":1,"other":2}"#);
        let mut base = baseline(text, concrete_hash());
        base.operation.judgments = vec![judgment("r1", "/p")];
        let pairs = [pair("r1", "/p")];
        assert_eq!(
            requested(&changes, Some(&base), &pairs),
            Vec::<String>::new()
        );
    }

    #[test]
    fn 前回の判定に無かった組は_変更点に関わらず入る() {
        let text = r#"{"p":"x"}"#;
        let changes = found(text, text);
        let base = baseline(text, concrete_hash());
        let pairs = [pair("r1", "/p")];
        assert_eq!(requested(&changes, Some(&base), &pairs), ["r1@/p"]);
    }

    #[test]
    fn すべてが変更点なら_判定の無い組がすべて入る() {
        let changes = Changes::find(None, &doc("{}"), &concrete_hash()).unwrap();
        let pairs = [pair("r1", "/p"), pair("r2", "/q")];
        assert_eq!(requested(&changes, None, &pairs), ["r1@/p", "r2@/q"]);
    }

    fn judgment(rule_id: &str, location: &str) -> crate::values::judgment::Judgment {
        use crate::values::judgment::{JudgedBy, Judgment, Verdict};
        use crate::values::judgment_target::JudgmentTarget;
        let target = JudgmentTarget::new(
            ContentHash::of(b"q"),
            rule_id,
            Path::new("a.json").unwrap(),
            pointer(location),
            ContentHash::of(b"v"),
        );
        Judgment::new(target, Verdict::Verified, JudgedBy::Ai, "r").unwrap()
    }
}
