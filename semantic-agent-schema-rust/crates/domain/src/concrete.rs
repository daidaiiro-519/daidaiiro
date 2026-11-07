use std::collections::HashMap;

use serde_json::Value;

use crate::canonical;
use crate::failure::{ErrorCode, Failure};
use crate::hash::ContentHash;
use crate::ids;
use crate::pointer::Pointer;
use crate::prompt_pair::PromptPair;
use crate::rule::Rule;
use crate::schema_definition::SchemaDefinition;

/// 値でなくスキーマの外のデータを持つキーワード。この中にスキーマは無いので歩かない。
const DATA_KEYWORDS: [&str; 5] = ["x-prompt", "enum", "const", "default", "examples"];

/// 子の名前を key に持つキーワード。この直下の key はキーワードでなく名前である。
const NAME_MAPS: [&str; 4] = [
    "properties",
    "$defs",
    "patternProperties",
    "dependentSchemas",
];

/// 判定する組。rule の id と、その rule が当たる値の位置。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RulePair {
    rule_id: String,
    instance_location: Pointer,
}

impl RulePair {
    pub fn new(rule_id: String, instance_location: Pointer) -> Self {
        Self {
            rule_id,
            instance_location,
        }
    }

    pub fn rule_id(&self) -> &str {
        &self.rule_id
    }

    pub fn instance_location(&self) -> &Pointer {
        &self.instance_location
    }
}

/// 値オブジェクト Concrete。具体スキーマ（`$schema` が Abstract の `$id` の JSON）が持つ rule の集まり。
/// x-prompt の位置（`$id` ＋ `#` ＋ JSON Pointer）ごとに、その位置の rule を持つ。
/// 守る不変条件は、rule の id が重ならないこと。参照先の定義（`SchemaDefinition`）の rule も同じ集まりに入れる。
///
/// 範囲の決め。読む rule の形は vocabulary の `x-prompt.rules` の要素（id ・ related_fields ・ bad ・ good の
/// related）までで、文面（rule ・ why ・ check）は読まない。文面の形は、スキーマの検査（vocabulary）が見る。
///
/// 内容のハッシュ（`digest`）は、判定の対象が「尋ねた内容」を識別するために使う。具体スキーマ全体と、参照先の定義の全部
/// （推移的）を、`$id` の昇順に、正規化して連結したもののハッシュである。サブスキーマ単位には狭めない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Concrete {
    id: String,
    sites: HashMap<String, Vec<Rule>>,
    digest: ContentHash,
}

impl Concrete {
    /// 具体スキーマか。`$schema` が Abstract の `$id` と同じ文字列であること。
    /// Abstract 自身や、共有の定義、通常の JSON は具体スキーマでない。
    pub fn is_concrete(root: &Value) -> bool {
        root.get("$schema").and_then(Value::as_str) == Some(ids::ABSTRACT)
    }

    /// 具体スキーマ `root` と、それが参照する定義から rule を集める。
    /// `$id` が無い ・ rule の形が違う ・ rule の id が重なるときは、`convention_violation` の Failure を返す。
    pub fn new(root: &Value, definitions: &[SchemaDefinition]) -> Result<Self, Failure> {
        let id = root
            .get("$id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                violation(
                    "",
                    "具体スキーマに文字列の $id が無い".to_owned(),
                    "ルートに $id を書く",
                )
            })?;
        let mut sites: HashMap<String, Vec<Rule>> = HashMap::new();
        let mut owners: HashMap<String, String> = HashMap::new();
        read_resource(id, root, &mut sites, &mut owners)?;
        let mut parsed: Vec<(&str, Value)> = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let value: Value = serde_json::from_str(definition.content()).map_err(|error| {
                Failure::new(
                    ErrorCode::InvalidJson,
                    definition.id(),
                    format!("{} が JSON として読めない（{error}）", definition.id()),
                    "参照先の定義の JSON の文法を直す",
                )
            })?;
            read_resource(definition.id(), &value, &mut sites, &mut owners)?;
            parsed.push((definition.id(), value));
        }
        Ok(Self {
            id: id.to_owned(),
            sites,
            digest: digest_of(root, parsed),
        })
    }

    /// 具体スキーマ全体（参照先の定義を含む）の、正規化した内容のハッシュ。
    /// どこか 1 字でも変われば別の値になる。参照しない定義は含まれない。
    pub fn digest(&self) -> &ContentHash {
        &self.digest
    }

    /// rule の id から rule を引く表。組ごとに `rule` を引くと、組の数 × rule の数になるため、まとめて引くときに使う。
    pub(crate) fn rules_by_id(&self) -> HashMap<&str, &Rule> {
        self.sites
            .values()
            .flatten()
            .map(|rule| (rule.id(), rule))
            .collect()
    }

    /// 具体スキーマの `$id`。
    pub fn id(&self) -> &str {
        &self.id
    }

    /// 持つ rule の数。
    pub fn rule_count(&self) -> usize {
        self.sites.values().map(Vec::len).sum()
    }

    /// id で rule を引く。
    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.sites.values().flatten().find(|rule| rule.id() == id)
    }

    /// いまの評価の組（`prompt_pairs`）から、判定する組を作る。
    /// 組は、いまの評価で通った x-prompt の位置だけから作る。変更点や前回の評価は使わない。
    /// 持たない位置の組（参照先の定義を渡していないもの）は、rule が無いので何も作らない。
    pub fn pairs(&self, prompt_pairs: &[PromptPair]) -> Vec<RulePair> {
        prompt_pairs
            .iter()
            .flat_map(|pair| {
                self.sites
                    .get(&decode_location(pair.schema_location()))
                    .into_iter()
                    .flatten()
                    .map(|rule| {
                        RulePair::new(rule.id().to_owned(), pair.instance_location().clone())
                    })
            })
            .collect()
    }
}

/// 具体スキーマと参照先の定義を、`$id` の昇順に正規化して連結し、ハッシュにする。
/// 定義の前に、`$id` の長さと `$id` を置く（`$id` と内容の境目が曖昧にならない）。
fn digest_of(root: &Value, mut definitions: Vec<(&str, Value)>) -> ContentHash {
    definitions.sort_by(|a, b| a.0.cmp(b.0));
    let mut bytes: Vec<u8> = Vec::new();
    canonical::write(root, &mut bytes);
    for (id, value) in &definitions {
        bytes.push(b'\n');
        bytes.extend_from_slice(&(id.len() as u64).to_be_bytes());
        bytes.extend_from_slice(id.as_bytes());
        bytes.push(b'\n');
        canonical::write(value, &mut bytes);
    }
    ContentHash::of(&bytes)
}

/// 評価が返す位置（`$id#/…`）の `#` より後ろは、URI の断片としてパーセントエンコードされている
/// （例 `/properties/%E9%A1%8C%E5%90%8D` は `/properties/題名`）。rule の位置は戻した形で持つので、引く前に戻す。
fn decode_location(location: &str) -> String {
    let Some((resource, fragment)) = location.split_once('#') else {
        return location.to_owned();
    };
    let bytes = fragment.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    format!("{resource}#{}", String::from_utf8_lossy(&decoded))
}

fn violation(path: &str, message: String, next_action: &str) -> Failure {
    Failure::new(ErrorCode::ConventionViolation, path, message, next_action)
}

/// 1 つのスキーマ（`$id` が `resource`）の中の x-prompt を集め、rule を `sites` に入れる。
/// `owners` は、rule の id から、それを書いた位置への対応。重なりを見つけるために持つ。
fn read_resource(
    resource: &str,
    root: &Value,
    sites: &mut HashMap<String, Vec<Rule>>,
    owners: &mut HashMap<String, String>,
) -> Result<(), Failure> {
    let mut found: Vec<(String, &Value)> = Vec::new();
    collect_prompts(resource, root, &mut Vec::new(), &mut found);
    for (location, prompt) in found {
        let rules = read_rules(&location, prompt)?;
        for rule in &rules {
            if let Some(earlier) = owners.insert(rule.id().to_owned(), location.clone()) {
                return Err(violation(
                    rule.id(),
                    format!(
                        "rule の id {:?} が重なっている（{earlier} と {location}）",
                        rule.id()
                    ),
                    "rule の id を、具体スキーマの中で重ならないように付け直す",
                ));
            }
        }
        sites.insert(location, rules);
    }
    Ok(())
}

/// `node` の中の x-prompt を、その位置（`$id#/…`）といっしょに集める。
fn collect_prompts<'a>(
    resource: &str,
    node: &'a Value,
    tokens: &mut Vec<String>,
    found: &mut Vec<(String, &'a Value)>,
) {
    match node {
        Value::Object(map) => {
            if let Some(prompt) = map.get("x-prompt") {
                found.push((location(resource, tokens), prompt));
            }
            for (key, child) in map {
                if DATA_KEYWORDS.contains(&key.as_str()) {
                    continue;
                }
                tokens.push(key.clone());
                match child {
                    Value::Object(named) if NAME_MAPS.contains(&key.as_str()) => {
                        for (name, value) in named {
                            tokens.push(name.clone());
                            collect_prompts(resource, value, tokens, found);
                            tokens.pop();
                        }
                    }
                    _ => collect_prompts(resource, child, tokens, found),
                }
                tokens.pop();
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                tokens.push(index.to_string());
                collect_prompts(resource, item, tokens, found);
                tokens.pop();
            }
        }
        _ => {}
    }
}

fn location(resource: &str, tokens: &[String]) -> String {
    let pointer = Pointer::from_tokens(tokens.iter().map(String::as_str));
    format!("{resource}#{pointer}")
}

/// x-prompt の rules を読み、Rule の並びにする。
fn read_rules(location: &str, prompt: &Value) -> Result<Vec<Rule>, Failure> {
    let rules = prompt
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            violation(
                location,
                format!("{location} の x-prompt に、配列の rules が無い"),
                "x-prompt に rules（配列）を書く",
            )
        })?;
    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| read_rule(&format!("{location}（rules の {index} 件目）"), rule))
        .collect()
}

fn read_rule(place: &str, rule: &Value) -> Result<Rule, Failure> {
    let id = rule.get("id").and_then(Value::as_str).ok_or_else(|| {
        violation(
            place,
            format!("{place} に文字列の id が無い"),
            "rule に id を書く",
        )
    })?;
    let related_fields = rule
        .get("related_fields")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            violation(
                place,
                format!("{place} に、配列の related_fields が無い"),
                "rule に related_fields（配列。無ければ空）を書く",
            )
        })?
        .iter()
        .map(|field| {
            field
                .as_str()
                .and_then(|text| Pointer::new(text).ok())
                .ok_or_else(|| {
                    violation(
                        place,
                        format!(
                            "{place} の related_fields に、JSON Pointer でない値 {field} がある"
                        ),
                        "related_fields を、インスタンスの JSON Pointer（例 /start）の文字列にする",
                    )
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut keys: Vec<&str> = Vec::new();
    for examples in ["bad", "good"] {
        for example in rule
            .get(examples)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(related) = example.get("related").and_then(Value::as_object) {
                keys.extend(related.keys().map(String::as_str));
            }
        }
    }
    Rule::new(id, related_fields, &keys)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::test_support::{branching, concrete, rule};

    const ID: &str = "urn:test:c:v1";

    fn prompt_pair(location: &str, instance: &str) -> PromptPair {
        PromptPair::new(location.to_owned(), Pointer::new(instance).unwrap())
    }

    fn rule_pairs(concrete: &Concrete, pairs: &[PromptPair]) -> Vec<(String, String)> {
        concrete
            .pairs(pairs)
            .iter()
            .map(|p| (p.rule_id().to_owned(), p.instance_location().to_string()))
            .collect()
    }

    fn owned(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    fn definition(id: &str, value: &Value) -> SchemaDefinition {
        SchemaDefinition::new(id.to_owned(), value.to_string())
    }

    /// Concrete::new の結果が `accepted` と食い違った行の説明。
    fn mismatches(cases: &[(&str, Value, Vec<SchemaDefinition>, bool)]) -> Vec<String> {
        cases
            .iter()
            .filter_map(|(name, root, definitions, accepted)| {
                let result = Concrete::new(root, definitions);
                let wrong = result.is_ok() != *accepted;
                let bad_code = result.as_ref().err().is_some_and(|f| {
                    f.code() != ErrorCode::ConventionViolation || f.next_action().is_empty()
                });
                (wrong || bad_code).then(|| (*name).to_owned())
            })
            .collect()
    }

    #[test]
    fn rule_の_id_の重なりの表() {
        let shared = json!({"$id": "urn:test:shared:v1", "x-prompt": {"meaning": "m", "when": "w",
            "rules": [rule("s", &[], &[])]}});
        let cases = [
            (
                "別の id なら通る",
                concrete(ID, vec![rule("a", &[], &[])], vec![rule("b", &[], &[])]),
                vec![],
                true,
            ),
            (
                "別の位置で同じ id",
                concrete(ID, vec![rule("a", &[], &[])], vec![rule("a", &[], &[])]),
                vec![],
                false,
            ),
            (
                "同じ位置で同じ id",
                concrete(ID, vec![rule("a", &[], &[]), rule("a", &[], &[])], vec![]),
                vec![],
                false,
            ),
            (
                "参照先の定義と同じ id",
                concrete(ID, vec![rule("s", &[], &[])], vec![]),
                vec![definition("urn:test:shared:v1", &shared)],
                false,
            ),
            (
                "参照先の定義と別の id",
                concrete(ID, vec![rule("a", &[], &[])], vec![]),
                vec![definition("urn:test:shared:v1", &shared)],
                true,
            ),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn 例の_related_のキーが_related_fields_に無い具体スキーマは拒否する() {
        let cases = [
            (
                "キーが related_fields に在る",
                concrete(ID, vec![rule("a", &["/k"], &["/k"])], vec![]),
                vec![],
                true,
            ),
            (
                "キーが related_fields に無い",
                concrete(ID, vec![rule("a", &["/k"], &["/other"])], vec![]),
                vec![],
                false,
            ),
            (
                "properties の中の x-prompt でも見る",
                concrete(ID, vec![], vec![rule("a", &[], &["/other"])]),
                vec![],
                false,
            ),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn rule_の形が違う具体スキーマは拒否する() {
        let no_id = json!({"$schema": ids::ABSTRACT, "$id": ID,
            "x-prompt": {"rules": [{"related_fields": []}]}});
        let no_rules = json!({"$schema": ids::ABSTRACT, "$id": ID, "x-prompt": {}});
        let bad_pointer = json!({"$schema": ids::ABSTRACT, "$id": ID,
            "x-prompt": {"rules": [{"id": "a", "related_fields": ["start"]}]}});
        let no_schema_id = json!({"$schema": ids::ABSTRACT, "x-prompt": {"rules": []}});
        let cases = [
            ("id が無い", no_id, vec![], false),
            ("rules が無い", no_rules, vec![], false),
            (
                "related_fields が JSON Pointer でない",
                bad_pointer,
                vec![],
                false,
            ),
            ("$id が無い", no_schema_id, vec![], false),
        ];
        assert_eq!(mismatches(&cases), Vec::<String>::new());
    }

    #[test]
    fn 参照先の定義が_json_でなければ_invalid_json() {
        let failure = Concrete::new(
            &concrete(ID, vec![], vec![]),
            &[SchemaDefinition::new(
                "urn:test:x:v1".to_owned(),
                "{".to_owned(),
            )],
        )
        .unwrap_err();
        assert_eq!(failure.code(), ErrorCode::InvalidJson);
        assert_eq!(failure.path(), "urn:test:x:v1");
    }

    #[test]
    fn 具体スキーマかどうかは_schema_が_abstract_の_id_かで決まる() {
        assert!(Concrete::is_concrete(&json!({"$schema": ids::ABSTRACT})));
        assert!(!Concrete::is_concrete(
            &json!({"$schema": "https://json-schema.org/draft/2020-12/schema"})
        ));
        assert!(!Concrete::is_concrete(&json!({"a": 1})));
        assert!(!Concrete::is_concrete(&json!([1])));
    }

    #[test]
    fn rule_を_id_で引け_数も数えられる() {
        let c = Concrete::new(
            &concrete(ID, vec![rule("a", &["/k"], &[])], vec![rule("b", &[], &[])]),
            &[],
        )
        .unwrap();
        assert_eq!(c.id(), ID);
        assert_eq!(c.rule_count(), 2);
        assert_eq!(c.rule("a").unwrap().related_fields().len(), 1);
        assert!(c.rule("none").is_none());
    }

    #[test]
    fn 組は_x_prompt_の位置の_rule_と_値の位置から作る() {
        let c = Concrete::new(
            &concrete(
                ID,
                vec![rule("a", &[], &[]), rule("a2", &[], &[])],
                vec![rule("b", &[], &[])],
            ),
            &[],
        )
        .unwrap();
        let pairs = [
            prompt_pair("urn:test:c:v1#", ""),
            prompt_pair("urn:test:c:v1#/properties/p", "/p"),
        ];
        assert_eq!(
            rule_pairs(&c, &pairs),
            owned(&[("a", ""), ("a2", ""), ("b", "/p")])
        );
    }

    #[test]
    fn 持たない位置の組は_何も作らない() {
        let c = Concrete::new(&concrete(ID, vec![rule("a", &[], &[])], vec![]), &[]).unwrap();
        let pairs = [
            prompt_pair("urn:other:v1#", ""),
            prompt_pair("urn:test:c:v1#/properties/none", "/none"),
        ];
        assert_eq!(rule_pairs(&c, &pairs), owned(&[]));
    }

    #[test]
    fn 枝が替わる具体スキーマでは_いま当たる_rule_の組だけが出る() {
        let c = Concrete::new(&branching(ID), &[]).unwrap();
        // kind が a の文書の評価は then の位置、b の文書の評価は else の位置の組を返す。
        let on_a = [prompt_pair("urn:test:c:v1#/then", "")];
        let on_b = [prompt_pair("urn:test:c:v1#/else", "")];
        assert_eq!(rule_pairs(&c, &on_a), owned(&[("ra", "")]));
        assert_eq!(rule_pairs(&c, &on_b), owned(&[("rb", "")]));
    }

    #[test]
    fn 参照先の定義の位置の組も_定義を渡せば作る() {
        let shared = json!({"$id": "urn:test:shared:v1",
            "properties": {"city": {"x-prompt": {"meaning": "m", "when": "w",
                "rules": [rule("city", &[], &[])]}}}});
        let c = Concrete::new(
            &concrete(ID, vec![], vec![]),
            &[definition("urn:test:shared:v1", &shared)],
        )
        .unwrap();
        let pairs = [prompt_pair(
            "urn:test:shared:v1#/properties/city",
            "/home/city",
        )];
        assert_eq!(rule_pairs(&c, &pairs), owned(&[("city", "/home/city")]));
    }

    #[test]
    fn 位置の断片はパーセントエンコードを戻してから引く() {
        let root = json!({"$schema": ids::ABSTRACT, "$id": ID,
            "properties": {"題名": {"x-prompt": {"meaning": "m", "when": "w",
                "rules": [rule("t", &[], &[])]}}}});
        let c = Concrete::new(&root, &[]).unwrap();
        let pairs = [
            prompt_pair("urn:test:c:v1#/properties/%E9%A1%8C%E5%90%8D", "/題名"),
            prompt_pair("urn:test:c:v1#/properties/%zz", "/x"),
        ];
        assert_eq!(rule_pairs(&c, &pairs), owned(&[("t", "/題名")]));
    }

    #[test]
    fn 名前が_キーワードと同じ_property_の_x_prompt_も位置を取れる() {
        let root = json!({"$schema": ids::ABSTRACT, "$id": ID,
            "properties": {"enum": {"x-prompt": {"meaning": "m", "when": "w",
                "rules": [rule("e", &[], &[])]}}}});
        let c = Concrete::new(&root, &[]).unwrap();
        let pairs = [prompt_pair("urn:test:c:v1#/properties/enum", "/enum")];
        assert_eq!(rule_pairs(&c, &pairs), owned(&[("e", "/enum")]));
    }
}
