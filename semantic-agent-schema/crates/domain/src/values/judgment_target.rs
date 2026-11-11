use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::aggregates::document::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::support::subtrees::Subtrees;
use crate::values::concrete::{Concrete, RulePair};
use crate::values::hash::ContentHash;
use crate::values::judgment::push_field;
use crate::values::path::Path;
use crate::values::pointer::Pointer;
use crate::values::related_field::RelatedField;

/// 識別関数の版。判定の対象のハッシュの作り方（何を ・ どの順で ・ どう正規化して混ぜるか）を変えるときは、上げる。
/// 版が違えば、同じ入力でも別の対象になり、古い判定は合わなくなる。
pub const IDENTITY_VERSION: u32 = 1;

/// 値オブジェクト JudgmentTarget（判定の対象）。判定が答える相手を、4 つのハッシュまたは値で決める。
///
/// - 尋ねた内容：具体スキーマ全体（参照先の定義の全部を含む）の正規化したハッシュと rule の id から決まるハッシュ
/// - path：文書の path
/// - 位置：rule が当たる値の位置（JSON Pointer）
/// - 値：その位置の部分木と、その rule の related_fields の位置の値の、正規化したハッシュ
///
/// 識別関数に版（`IDENTITY_VERSION`）を付ける。JSON は正規化してからハッシュを取るので、字下げ ・ 空白 ・ キーの並びには依らない。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JudgmentTarget {
    version: u32,
    query: [u8; 32],
    rule_id: Arc<str>,
    path: Path,
    instance_location: Pointer,
    value: [u8; 32],
}

impl JudgmentTarget {
    /// 現在の版の対象を作る。
    /// `rule_id` は尋ねた内容のハッシュに混ざっている rule の id で、読む側が rule を示せるように持つ。
    pub fn new(
        query: ContentHash,
        rule_id: &str,
        path: Path,
        instance_location: Pointer,
        value: ContentHash,
    ) -> Self {
        Self::with_version(
            IDENTITY_VERSION,
            query.to_digest(),
            Arc::from(rule_id),
            path,
            instance_location,
            value.to_digest(),
        )
    }

    /// ハッシュの 32 バイトから作る。大量に作るときは、16 進の文字列を経由しない。
    fn from_digests(
        query: [u8; 32],
        rule_id: Arc<str>,
        path: Path,
        instance_location: Pointer,
        value: [u8; 32],
    ) -> Self {
        Self::with_version(
            IDENTITY_VERSION,
            query,
            rule_id,
            path,
            instance_location,
            value,
        )
    }

    fn with_version(
        version: u32,
        query: [u8; 32],
        rule_id: Arc<str>,
        path: Path,
        instance_location: Pointer,
        value: [u8; 32],
    ) -> Self {
        Self {
            version,
            query,
            rule_id,
            path,
            instance_location,
            value,
        }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    /// 尋ねた内容のハッシュ。
    pub fn query_hash(&self) -> ContentHash {
        ContentHash::from_digest(&self.query)
    }

    /// 尋ねた内容に混ざっている rule の id。
    pub fn rule_id(&self) -> &str {
        &self.rule_id
    }

    /// 尋ねた内容のハッシュの 32 バイトの値。
    pub fn query_digest(&self) -> &[u8; 32] {
        &self.query
    }

    /// 値のハッシュの 32 バイトの値。
    pub fn value_digest(&self) -> &[u8; 32] {
        &self.value
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// rule が当たる値の位置。
    pub fn instance_location(&self) -> &Pointer {
        &self.instance_location
    }

    /// 値のハッシュ。
    pub fn value_hash(&self) -> ContentHash {
        ContentHash::from_digest(&self.value)
    }

    /// 対象の全体を 1 つにしたハッシュ。版を含む。
    pub fn id(&self) -> ContentHash {
        let mut bytes = Vec::new();
        push_field(&mut bytes, &self.version.to_be_bytes());
        push_field(&mut bytes, &self.query);
        push_field(&mut bytes, self.path.as_str().as_bytes());
        push_field(&mut bytes, self.instance_location.as_str().as_bytes());
        push_field(&mut bytes, &self.value);
        ContentHash::of(&bytes)
    }
}

/// 組ごとに判定の対象を作る。戻り値は `pairs` と同じ並びで、組を対象と組にして返す。
/// 文書は 1 回だけ読み、木を 1 回だけ歩く（位置ごとに部分木を歩き直さない）。
/// 文書が JSON でなければ `invalid_json`、組の rule が `concrete` に無ければ `convention_violation` の Failure を返す。
pub fn judgment_targets(
    concrete: &Concrete,
    document: &Document,
    pairs: Vec<RulePair>,
) -> Result<Vec<(RulePair, JudgmentTarget)>, Failure> {
    let rules = concrete.rules_by_id();
    let mut related: Vec<&[RelatedField]> = Vec::with_capacity(pairs.len());
    for pair in &pairs {
        let rule = rules.get(pair.rule_id()).ok_or_else(|| {
            Failure::new(
                ErrorCode::ConventionViolation,
                pair.rule_id(),
                format!(
                    "組の rule {} が、具体スキーマ {} に無い",
                    pair.rule_id(),
                    concrete.id()
                ),
                "具体スキーマに在る rule の id の組だけを渡す",
            )
        })?;
        related.push(rule.related_fields());
    }
    let values = value_hashes(document, &pairs, &related)?;
    let mut queries: HashMap<Arc<str>, [u8; 32]> = HashMap::new();
    let made: Vec<(RulePair, JudgmentTarget)> = pairs
        .into_iter()
        .zip(values)
        .map(|(pair, value)| {
            let rule_id = Arc::clone(pair.shared_rule_id());
            let query = *queries
                .entry(Arc::clone(&rule_id))
                .or_insert_with(|| query_hash(concrete, &rule_id));
            let target = JudgmentTarget::from_digests(
                query,
                rule_id,
                document.path().clone(),
                pair.instance_location().clone(),
                value,
            );
            (pair, target)
        })
        .collect();
    Ok(made)
}

/// 組ごとの値のハッシュ。木と部分木の範囲は、ここで作ってここで捨てる（対象を作る間は持たない）。
fn value_hashes(
    document: &Document,
    pairs: &[RulePair],
    related: &[&[RelatedField]],
) -> Result<Vec<[u8; 32]>, Failure> {
    let root = document.json()?;
    // 相対の位置は、組の値の位置から、ルートからの位置に解決する。解決できない位置は、文書に無い位置として扱う。
    let resolved: Vec<Vec<Option<Cow<'_, Pointer>>>> = pairs
        .iter()
        .zip(related)
        .map(|(pair, fields)| {
            fields
                .iter()
                .map(|field| field.resolve(pair.instance_location()))
                .collect()
        })
        .collect();
    let wanted = pairs.iter().zip(&resolved).flat_map(|(pair, places)| {
        std::iter::once(pair.instance_location()).chain(places.iter().flatten().map(AsRef::as_ref))
    });
    let subtrees = Subtrees::collect(&root, wanted, pairs.len());
    let mut related_digests: HashMap<&str, Option<[u8; 32]>> = HashMap::new();
    Ok(pairs
        .iter()
        .zip(related)
        .zip(&resolved)
        .map(|((pair, fields), places)| {
            value_hash(
                &subtrees,
                &mut related_digests,
                pair.instance_location(),
                fields,
                places,
            )
        })
        .collect())
}

/// 尋ねた内容のハッシュ。具体スキーマ全体のハッシュと rule の id から決まる。
fn query_hash(concrete: &Concrete, rule_id: &str) -> [u8; 32] {
    let mut bytes = Vec::new();
    push_field(&mut bytes, concrete.digest().as_str().as_bytes());
    push_field(&mut bytes, rule_id.as_bytes());
    Sha256::digest(&bytes).into()
}

/// 値のハッシュ。位置の部分木と、related_fields の位置の部分木を、位置の文字列といっしょに混ぜる。
/// 位置の部分木のバイト列はそのまま混ぜる。related_fields の部分木は、同じ位置を何度も使うので、ハッシュに縮めて覚える。
/// 文書に無い位置は、無いことを 1 バイトで混ぜる（値が null の位置とは別になる）。
fn value_hash<'p>(
    subtrees: &Subtrees<'_>,
    related_digests: &mut HashMap<&'p str, Option<[u8; 32]>>,
    location: &Pointer,
    related: &[RelatedField],
    places: &'p [Option<Cow<'_, Pointer>>],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((location.as_str().len() as u32).to_be_bytes());
    hasher.update(location.as_str().as_bytes());
    match subtrees.get(location) {
        Some(bytes) => {
            hasher.update([TAG_BYTES]);
            hasher.update((bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        }
        None => hasher.update([TAG_ABSENT]),
    }
    for (field, place) in related.iter().zip(places) {
        hasher.update((field.as_str().len() as u32).to_be_bytes());
        hasher.update(field.as_str().as_bytes());
        let digest = place.as_deref().and_then(|pointer| {
            *related_digests.entry(pointer.as_str()).or_insert_with(|| {
                subtrees
                    .get(pointer)
                    .map(|bytes| Sha256::digest(bytes).into())
            })
        });
        match digest {
            Some(digest) => {
                hasher.update([TAG_DIGEST]);
                hasher.update(digest);
            }
            None => hasher.update([TAG_ABSENT]),
        }
    }
    hasher.finalize().into()
}

/// 値のハッシュに混ぜる、部分木の表し方の印。
const TAG_ABSENT: u8 = 0;
const TAG_BYTES: u8 = 1;
const TAG_DIGEST: u8 = 2;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::test_support::{branching, concrete, rule};
    use crate::values::schema_definition::SchemaDefinition;

    const ID: &str = "urn:test:c:v1";

    fn doc(text: &str) -> Document {
        Document::new(Path::new("a.json").unwrap(), text.as_bytes().to_vec())
    }

    fn pair(rule_id: &str, location: &str) -> RulePair {
        RulePair::new(rule_id.to_owned(), Pointer::new(location).unwrap())
    }

    /// ルートの rule `r1`（related_fields は /start）。
    fn schema(extra: Vec<serde_json::Value>) -> Concrete {
        let mut rules = vec![rule("r1", &["/start"], &[])];
        rules.extend(extra);
        Concrete::new(&concrete(ID, rules, vec![]), &[]).unwrap()
    }

    fn id_of(concrete: &Concrete, text: &str, rule_id: &str, location: &str) -> ContentHash {
        judgment_targets(concrete, &doc(text), vec![pair(rule_id, location)])
            .unwrap()
            .remove(0)
            .1
            .id()
    }

    /// 表の 1 行。説明 ・ 前の文書 ・ 後の文書 ・ 同じ対象か。
    type Case = (&'static str, &'static str, &'static str, bool);

    fn mismatches(concrete: &Concrete, cases: &[Case]) -> Vec<&'static str> {
        cases
            .iter()
            .filter(|(_, before, after, same)| {
                let a = id_of(concrete, before, "r1", "/p");
                let b = id_of(concrete, after, "r1", "/p");
                (a == b) != *same
            })
            .map(|(name, ..)| *name)
            .collect()
    }

    #[test]
    fn 反例の表() {
        let concrete = schema(vec![]);
        let cases: [Case; 8] = [
            (
                "字下げと空白とキーの並びだけ",
                r#"{"p":"x","start":1,"end":2}"#,
                "{\n  \"end\": 2,\n  \"p\": \"x\",\n  \"start\": 1\n}",
                true,
            ),
            (
                "1字の直し",
                r#"{"p":"x","start":1}"#,
                r#"{"p":"y","start":1}"#,
                false,
            ),
            (
                "related_fields の値が変わる",
                r#"{"p":"x","start":1}"#,
                r#"{"p":"x","start":2}"#,
                false,
            ),
            (
                "related_fields でない値が変わる",
                r#"{"p":"x","start":1,"end":1}"#,
                r#"{"p":"x","start":1,"end":2}"#,
                true,
            ),
            (
                "related_fields の位置が無くなる",
                r#"{"p":"x","start":null}"#,
                r#"{"p":"x"}"#,
                false,
            ),
            (
                "位置の部分木の中の直し",
                r#"{"p":{"a":[1]},"start":1}"#,
                r#"{"p":{"a":[2]},"start":1}"#,
                false,
            ),
            (
                "配列の並びの入れ替え",
                r#"{"p":[1,2],"start":1}"#,
                r#"{"p":[2,1],"start":1}"#,
                false,
            ),
            (
                "数値と文字列",
                r#"{"p":1,"start":1}"#,
                r#"{"p":"1","start":1}"#,
                false,
            ),
        ];
        assert_eq!(mismatches(&concrete, &cases), Vec::<&str>::new());
    }

    #[test]
    fn 元に戻すと同じ対象() {
        let concrete = schema(vec![]);
        let original = id_of(&concrete, r#"{"p":"x","start":1}"#, "r1", "/p");
        let edited = id_of(&concrete, r#"{"p":"x","start":2}"#, "r1", "/p");
        let restored = id_of(&concrete, r#"{"p":"x","start":1}"#, "r1", "/p");
        assert_ne!(original, edited);
        assert_eq!(original, restored);
    }

    #[test]
    fn 同じ位置と値でも_rule_が別なら別の対象() {
        let concrete = schema(vec![rule("r2", &["/start"], &[])]);
        let text = r#"{"p":"x","start":1}"#;
        assert_ne!(
            id_of(&concrete, text, "r1", "/p"),
            id_of(&concrete, text, "r2", "/p")
        );
    }

    #[test]
    fn 同じ値でも_位置か_path_が別なら別の対象() {
        let concrete = schema(vec![]);
        let text = r#"{"p":"x","q":"x","start":1}"#;
        let at_p = id_of(&concrete, text, "r1", "/p");
        let at_q = id_of(&concrete, text, "r1", "/q");
        let other_path = judgment_targets(
            &concrete,
            &Document::new(Path::new("b.json").unwrap(), text.as_bytes().to_vec()),
            vec![pair("r1", "/p")],
        )
        .unwrap()
        .remove(0)
        .1
        .id();
        assert_ne!(at_p, at_q);
        assert_ne!(at_p, other_path);
    }

    #[test]
    fn 別のブランチ_同じ位置と値でも_当たる_rule_が別なら別の対象() {
        let concrete = Concrete::new(&branching(ID), &[]).unwrap();
        let text = r#"{"kind":"a"}"#;
        assert_ne!(
            id_of(&concrete, text, "ra", "/kind"),
            id_of(&concrete, text, "rb", "/kind")
        );
    }

    #[test]
    fn 具体スキーマの1字の直しで_全部の対象が変わる() {
        let before = schema(vec![]);
        let after = Concrete::new(
            &concrete(
                ID,
                vec![rule("r1", &["/start"], &[])],
                vec![rule("p1", &[], &[])],
            ),
            &[],
        )
        .unwrap();
        let text = r#"{"p":"x","start":1}"#;
        assert_ne!(
            id_of(&before, text, "r1", "/p"),
            id_of(&after, text, "r1", "/p")
        );
    }

    fn with_definition(content: &str) -> Concrete {
        let root = concrete(ID, vec![rule("r1", &[], &[])], vec![]);
        let shared = SchemaDefinition::new("urn:test:shared:v1".to_owned(), content.to_owned());
        Concrete::new(&root, &[shared]).unwrap()
    }

    #[test]
    fn 参照先の定義を直すと_その定義を参照する具体スキーマの対象が変わる() {
        let text = r#"{"p":"x"}"#;
        let before = with_definition(r#"{"$id":"urn:test:shared:v1","type":"string"}"#);
        let after = with_definition(r#"{"$id":"urn:test:shared:v1","type":"number"}"#);
        let reformatted =
            with_definition("{ \"type\": \"string\",\n \"$id\": \"urn:test:shared:v1\" }");
        let a = id_of(&before, text, "r1", "/p");
        assert_ne!(a, id_of(&after, text, "r1", "/p"));
        assert_eq!(a, id_of(&reformatted, text, "r1", "/p"));
    }

    #[test]
    fn 参照しない定義を直しても_対象は変わらない() {
        let text = r#"{"p":"x"}"#;
        let definition = |id: &str, kind: &str| {
            SchemaDefinition::new(
                id.to_owned(),
                format!(r#"{{"$id":"{id}","type":"{kind}"}}"#),
            )
        };
        let root = concrete(ID, vec![rule("r1", &[], &[])], vec![]);
        let shared = definition("urn:test:shared:v1", "string");
        // x は shared だけを参照し、y は shared と other を参照する。other を直すと、y だけが変わる。
        let x = Concrete::new(&root, std::slice::from_ref(&shared)).unwrap();
        let y_before = Concrete::new(
            &root,
            &[shared.clone(), definition("urn:test:other:v1", "string")],
        )
        .unwrap();
        let y_after =
            Concrete::new(&root, &[shared, definition("urn:test:other:v1", "number")]).unwrap();
        assert_ne!(
            id_of(&y_before, text, "r1", "/p"),
            id_of(&y_after, text, "r1", "/p")
        );
        assert_ne!(x.digest(), y_before.digest());
    }

    #[test]
    fn 参照先の定義の並びが違っても_対象は同じ() {
        let root = concrete(ID, vec![rule("r1", &[], &[])], vec![]);
        let one = SchemaDefinition::new(
            "urn:test:a:v1".to_owned(),
            r#"{"$id":"urn:test:a:v1"}"#.to_owned(),
        );
        let two = SchemaDefinition::new(
            "urn:test:b:v1".to_owned(),
            r#"{"$id":"urn:test:b:v1"}"#.to_owned(),
        );
        let forward = Concrete::new(&root, &[one.clone(), two.clone()]).unwrap();
        let backward = Concrete::new(&root, &[two, one]).unwrap();
        assert_eq!(forward.digest(), backward.digest());
    }

    #[test]
    fn 識別関数の版が違えば_同じ入力でも別の対象() {
        let make = |version| {
            JudgmentTarget::with_version(
                version,
                [1; 32],
                Arc::from("r"),
                Path::new("a.json").unwrap(),
                Pointer::new("/p").unwrap(),
                [2; 32],
            )
            .id()
        };
        assert_ne!(make(IDENTITY_VERSION), make(IDENTITY_VERSION + 1));
        assert_eq!(
            JudgmentTarget::new(
                ContentHash::of(b"q"),
                "r",
                Path::new("a.json").unwrap(),
                Pointer::new("/p").unwrap(),
                ContentHash::of(b"v")
            )
            .version(),
            IDENTITY_VERSION
        );
    }

    #[test]
    fn 識別関数の版1の出力は固定されている() {
        let concrete = schema(vec![]);
        assert_eq!(
            id_of(&concrete, r#"{"p":"x","start":1}"#, "r1", "/p").as_str(),
            "sha256:85808ff6ea189b1760ef9e823a7477a136e25b70a66a979bcf2f1a0315acd8f6"
        );
    }

    #[test]
    fn 相対の位置は_組の値の位置から数えて関連する値になる() {
        let concrete = Concrete::new(
            &concrete(ID, vec![rule("r1", &["1/start"], &[])], vec![]),
            &[],
        )
        .unwrap();
        let id = |text: &str, location: &str| id_of(&concrete, text, "r1", location);
        let before = r#"{"a":{"p":"x","start":1},"b":{"p":"x","start":9}}"#;
        let cases: [(&str, &str, &str, bool); 3] = [
            (
                "同じ親の兄弟が変わる",
                r#"{"a":{"p":"x","start":2},"b":{"p":"x","start":9}}"#,
                "/a/p",
                false,
            ),
            (
                "別の親の兄弟が変わる",
                r#"{"a":{"p":"x","start":1},"b":{"p":"x","start":8}}"#,
                "/a/p",
                true,
            ),
            (
                "もう一方の位置では、その親の兄弟が変わると別の対象になる",
                r#"{"a":{"p":"x","start":1},"b":{"p":"x","start":8}}"#,
                "/b/p",
                false,
            ),
        ];
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(_, after, location, same)| {
                (id(before, location) == id(after, location)) != *same
            })
            .map(|(name, ..)| *name)
            .collect();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn ルートより上へ出る相対の位置は_文書に無い位置として扱う() {
        let concrete = Concrete::new(
            &concrete(ID, vec![rule("r1", &["2/start"], &[])], vec![]),
            &[],
        )
        .unwrap();
        let with = |text: &str| id_of(&concrete, text, "r1", "/p");
        assert_eq!(
            with(r#"{"p":"x","start":1}"#),
            with(r#"{"p":"x","start":2}"#)
        );
    }

    #[test]
    fn 文書が_json_でなければ_invalid_json() {
        let failure =
            judgment_targets(&schema(vec![]), &doc("{"), vec![pair("r1", "/p")]).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::InvalidJson);
        assert_eq!(failure.path(), "a.json");
    }

    #[test]
    fn 具体スキーマに無い_rule_の組は_convention_violation() {
        let failure =
            judgment_targets(&schema(vec![]), &doc("{}"), vec![pair("zz", "/p")]).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ConventionViolation);
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn 組と同じ並びで_対象を返す() {
        let concrete = schema(vec![rule("r2", &[], &[])]);
        let pairs = vec![pair("r2", "/p"), pair("r1", "/p"), pair("r1", "")];
        let made =
            judgment_targets(&concrete, &doc(r#"{"p":"x","start":1}"#), pairs.clone()).unwrap();
        let order: Vec<RulePair> = made.iter().map(|(p, _)| p.clone()).collect();
        let locations: Vec<&str> = made
            .iter()
            .map(|(_, s)| s.instance_location().as_str())
            .collect();
        assert_eq!(order, pairs);
        assert_eq!(locations, ["/p", "/p", ""]);
    }
}
