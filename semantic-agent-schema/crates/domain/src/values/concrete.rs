use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::failure::{ErrorCode, Failure};
use crate::support::canonical;
use crate::support::ids;
use crate::values::hash::ContentHash;
use crate::values::pointer::Pointer;
use crate::values::prompt_pair::PromptPair;
use crate::values::related_field::RelatedField;
use crate::values::rule::Rule;
use crate::values::schema_definition::SchemaDefinition;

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
    rule_id: Arc<str>,
    instance_location: Pointer,
}

impl RulePair {
    /// `rule_id` は文字列でも共有の文字列でもよい。同じ rule の組を大量に作るときは、共有の文字列を渡して複製を避ける。
    pub fn new(rule_id: impl Into<Arc<str>>, instance_location: Pointer) -> Self {
        Self {
            rule_id: rule_id.into(),
            instance_location,
        }
    }

    pub fn rule_id(&self) -> &str {
        &self.rule_id
    }

    pub fn instance_location(&self) -> &Pointer {
        &self.instance_location
    }

    pub(crate) fn shared_rule_id(&self) -> &Arc<str> {
        &self.rule_id
    }
}

/// 値オブジェクト Concrete。具体スキーマ（`$schema` が Abstract の `$id` の JSON）が持つ rule の集まり。
/// x-prompt の位置（`$id` ＋ `#` ＋ JSON Pointer）ごとに、その位置の rule を持つ。
/// 守る不変条件は、rule の id が重ならないこと。参照先の定義（`SchemaDefinition`）の rule も同じ集まりに入れる。
///
/// 範囲の決め。読む rule の形は vocabulary の `x-prompt.rules` の要素（id ・ related_fields ・ bad ・ good の
/// related）までで、文面（rule ・ why）は読まない。文面の形は、スキーマの検査（vocabulary）が見る。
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

    /// 文書を判定する rule を持つスキーマか。具体スキーマか、Abstract 自身である。
    /// 具体スキーマは Abstract に従う文書で、その x-prompt の位置を Abstract の rule で判定するので、
    /// Abstract は rule を持つスキーマとして扱う。
    pub fn judges_documents(root: &Value) -> bool {
        Self::is_concrete(root) || root.get("$id").and_then(Value::as_str) == Some(ids::ABSTRACT)
    }

    /// 具体スキーマ `root` と、それが参照する定義から rule を集める。
    /// `$id` が無い ・ rule の形が違う ・ rule の id が重なるときは、`convention_violation` の Failure を返す。
    pub fn new(root: &Value, definitions: &[SchemaDefinition]) -> Result<Self, Failure> {
        let Some(id) = id_of(root) else {
            return Err(missing_id().into_failure());
        };
        let gathered = gather(id, root, definitions)?;
        match gathered.problems.into_iter().next() {
            Some(problem) => Err(problem.into_failure()),
            None => Ok(Self {
                id: id.to_owned(),
                sites: gathered.sites,
                digest: gathered.digest,
            }),
        }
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
    /// 組は、値の位置の文字列の昇順に並べる（同じ位置の組は、評価の順のまま）。評価の順に依らず、同じ文書から同じ並びになる。
    pub fn pairs(&self, prompt_pairs: &[PromptPair]) -> Vec<RulePair> {
        // 位置の文字列の戻しと rule の引き当ては、同じ位置を持つ組が大量にあるので、位置ごとに 1 回だけ行う。
        let mut rules_at: HashMap<&str, &[Rule]> = HashMap::new();
        let mut pairs: Vec<RulePair> = Vec::with_capacity(prompt_pairs.len());
        for pair in prompt_pairs {
            let rules = *rules_at.entry(pair.schema_location()).or_insert_with(|| {
                self.sites
                    .get(&decode_location(pair.schema_location()))
                    .map_or(&[][..], Vec::as_slice)
            });
            pairs.extend(rules.iter().map(|rule| {
                RulePair::new(
                    Arc::clone(rule.shared_id()),
                    pair.instance_location().clone(),
                )
            }));
        }
        pairs.sort_by(|a, b| {
            a.instance_location()
                .as_str()
                .cmp(b.instance_location().as_str())
        });
        pairs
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

/// 作法の違反 1 件。値の位置（具体スキーマの中の JSON Pointer）と文面と次にすることを持つ。
/// 集めて数えるときはそのまま使い、1 件で拒否するときは Failure にする。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Problem {
    pointer: Pointer,
    subject: String,
    message: String,
    next_action: String,
}

impl Problem {
    pub(crate) fn new(pointer: Pointer, subject: &str, message: String, next_action: &str) -> Self {
        Self {
            pointer,
            subject: subject.to_owned(),
            message,
            next_action: next_action.to_owned(),
        }
    }

    pub(crate) fn pointer(&self) -> &Pointer {
        &self.pointer
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn into_failure(self) -> Failure {
        Failure::new(
            ErrorCode::ConventionViolation,
            &self.subject,
            self.message,
            &self.next_action,
        )
        .with_instance_location(self.pointer)
    }
}

/// `at`（JSON Pointer）の下の `name` の位置。
fn child(at: &str, name: &str) -> Pointer {
    let escaped = name.replace('~', "~0").replace('/', "~1");
    Pointer::new(&format!("{at}/{escaped}")).unwrap_or_else(|_| Pointer::from_tokens([name]))
}

fn id_of(root: &Value) -> Option<&str> {
    root.get("$id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

fn missing_id() -> Problem {
    Problem::new(
        child("", "$id"),
        "",
        "具体スキーマに文字列の $id が無い".to_owned(),
        "ルートに $id を書く",
    )
}

/// 具体スキーマと参照先の定義から集めたもの。
struct Gathered {
    sites: HashMap<String, Vec<Rule>>,
    problems: Vec<Problem>,
    digest: ContentHash,
}

/// rule を集める。作法の違反は、見つけたものをすべて `problems` に入れる。
/// 参照先の定義が JSON として読めなければ、集められないので Failure を返す。
fn gather(id: &str, root: &Value, definitions: &[SchemaDefinition]) -> Result<Gathered, Failure> {
    let mut sites: HashMap<String, Vec<Rule>> = HashMap::new();
    let mut owners: HashMap<String, String> = HashMap::new();
    let mut problems: Vec<Problem> = Vec::new();
    read_resource(id, root, &mut sites, &mut owners, &mut problems);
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
        read_resource(
            definition.id(),
            &value,
            &mut sites,
            &mut owners,
            &mut problems,
        );
        parsed.push((definition.id(), value));
    }
    Ok(Gathered {
        sites,
        problems,
        digest: digest_of(root, parsed),
    })
}

/// 具体スキーマの rule の作法の違反を、すべて返す。`$id` が無いときは、それを 1 件として返す。
/// 参照先の定義が JSON として読めなければ Failure。
pub(crate) fn rule_problems(
    root: &Value,
    definitions: &[SchemaDefinition],
) -> Result<Vec<Problem>, Failure> {
    match id_of(root) {
        Some(id) => Ok(gather(id, root, definitions)?.problems),
        None => Ok(vec![missing_id()]),
    }
}

/// 1 つのスキーマ（`$id` が `resource`）の中の x-prompt を集め、rule を `sites` に入れる。
/// `owners` は、rule の id から、それを書いた位置への対応。重なりを見つけるために持つ。
fn read_resource(
    resource: &str,
    root: &Value,
    sites: &mut HashMap<String, Vec<Rule>>,
    owners: &mut HashMap<String, String>,
    problems: &mut Vec<Problem>,
) {
    let mut found: Vec<(String, &Value)> = Vec::new();
    collect_prompts(resource, root, &mut Vec::new(), &mut found);
    for (location, prompt) in found {
        // `location` は `<resource>#<node の位置>`。x-prompt はその node の下にある。
        let prompt_at = format!("{}/x-prompt", &location[resource.len() + 1..]);
        let read = read_rules(&location, &prompt_at, prompt, problems);
        for (id, rule_at) in &read.ids {
            if let Some(earlier) = owners.insert(id.clone(), location.clone()) {
                problems.push(Problem::new(
                    child(rule_at, "id"),
                    id,
                    format!("rule の id {id:?} が重なっている（{earlier} と {location}）"),
                    "rule の id を、具体スキーマの中で重ならないように付け直す",
                ));
            }
        }
        sites.insert(location, read.rules);
    }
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

/// x-prompt の rules を読んだ結果。
struct ReadRules {
    /// 読めた rule。
    rules: Vec<Rule>,
    /// rule の id と、その rule の位置。ほかの違反で rule が読めなくても、id の重なりを見るために持つ。
    ids: Vec<(String, String)>,
}

/// x-prompt の rules を読み、Rule の並びにする。読めない rule は、違反として `problems` に入れる。
fn read_rules(
    location: &str,
    prompt_at: &str,
    prompt: &Value,
    problems: &mut Vec<Problem>,
) -> ReadRules {
    let mut read = ReadRules {
        rules: Vec::new(),
        ids: Vec::new(),
    };
    let Some(rules) = prompt.get("rules").and_then(Value::as_array) else {
        problems.push(Problem::new(
            child(prompt_at, "rules"),
            location,
            format!("{location} の x-prompt に、配列の rules が無い"),
            "x-prompt に rules（配列）を書く",
        ));
        return read;
    };
    for (index, rule) in rules.iter().enumerate() {
        let rule_at = format!("{}/{index}", child(prompt_at, "rules"));
        if let Some(id) = rule
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            read.ids.push((id.to_owned(), rule_at.clone()));
        }
        let place = format!("{location}（rules の {index} 件目）");
        read.rules
            .extend(read_rule(&place, &rule_at, rule, problems));
    }
    read
}

/// rule 1 件を読む。直すところごとに違反を 1 件ずつ `problems` に入れる。
fn read_rule(
    place: &str,
    rule_at: &str,
    rule: &Value,
    problems: &mut Vec<Problem>,
) -> Option<Rule> {
    let id = match rule.get("id").and_then(Value::as_str) {
        Some("") => {
            problems.push(Problem::new(
                child(rule_at, "id"),
                "",
                "rule の id が空である".to_owned(),
                "rule に、空でない id を書く",
            ));
            None
        }
        Some(id) => Some(id),
        None => {
            problems.push(Problem::new(
                child(rule_at, "id"),
                place,
                format!("{place} に文字列の id が無い"),
                "rule に id を書く",
            ));
            None
        }
    };
    let related_at = child(rule_at, "related_fields");
    let related_fields = read_related_fields(place, &related_at, rule, problems);
    let (id, related_fields) = (id?, related_fields?);
    let keys = example_keys(rule);
    Rule::new(id, related_fields, &keys)
        .map_err(|failure| {
            problems.push(Problem::new(
                related_at,
                failure.path(),
                failure.message().to_owned(),
                failure.next_action(),
            ));
        })
        .ok()
}

fn read_related_fields(
    place: &str,
    related_at: &Pointer,
    rule: &Value,
    problems: &mut Vec<Problem>,
) -> Option<Vec<RelatedField>> {
    let Some(fields) = rule.get("related_fields").and_then(Value::as_array) else {
        problems.push(Problem::new(
            related_at.clone(),
            place,
            format!("{place} に、配列の related_fields が無い"),
            "rule に related_fields（配列。無ければ空）を書く",
        ));
        return None;
    };
    let parsed: Result<Vec<RelatedField>, &Value> = fields
        .iter()
        .map(|field| {
            field
                .as_str()
                .and_then(|text| RelatedField::new(text).ok())
                .ok_or(field)
        })
        .collect();
    parsed
        .map_err(|field| {
            problems.push(Problem::new(
                related_at.clone(),
                place,
                format!("{place} の related_fields に、JSON Pointer でも相対 JSON Pointer でもない値 {field} がある"),
                "related_fields を、インスタンスの JSON Pointer（例 /start）か、相対 JSON Pointer（例 1/start）の文字列にする",
            ));
        })
        .ok()
}

/// bad と good の全部の例の `related` のキー。
fn example_keys(rule: &Value) -> Vec<&str> {
    ["bad", "good"]
        .into_iter()
        .filter_map(|examples| rule.get(examples).and_then(Value::as_array))
        .flatten()
        .filter_map(|example| example.get("related").and_then(Value::as_object))
        .flat_map(|related| related.keys().map(String::as_str))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::support::test_support::{branching, concrete, rule};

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
        let shared = json!({"$id": "urn:test:shared:v1", "x-prompt": {"meaning": "m",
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
            (
                "related_fields が末尾 # の相対 JSON Pointer",
                json!({"$schema": ids::ABSTRACT, "$id": ID,
                    "x-prompt": {"rules": [{"id": "a", "related_fields": ["1#"]}]}}),
                vec![],
                false,
            ),
            (
                "related_fields が相対 JSON Pointer",
                json!({"$schema": ids::ABSTRACT, "$id": ID,
                    "x-prompt": {"rules": [{"id": "a", "related_fields": ["1/start"]}]}}),
                vec![],
                true,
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
    fn 共有の位置の文字列で作った組は_文字列で作った組と同じ組を作る() {
        let c = Concrete::new(
            &concrete(ID, vec![rule("a", &[], &[])], vec![rule("b", &[], &[])]),
            &[],
        )
        .unwrap();
        let shared: Arc<str> = Arc::from("urn:test:c:v1#/properties/p");
        let from_shared = [
            PromptPair::new(Arc::clone(&shared), Pointer::new("/p/0").unwrap()),
            PromptPair::new(shared, Pointer::new("/p/1").unwrap()),
        ];
        let from_text = [
            prompt_pair("urn:test:c:v1#/properties/p", "/p/0"),
            prompt_pair("urn:test:c:v1#/properties/p", "/p/1"),
        ];
        assert_eq!(c.pairs(&from_shared), c.pairs(&from_text));
        assert_eq!(c.pairs(&from_shared).len(), 2);
    }

    #[test]
    fn 同じ_rule_の組は_rule_の_id_の文字列を共有する() {
        let c = Concrete::new(&concrete(ID, vec![rule("a", &[], &[])], vec![]), &[]).unwrap();
        let pairs = c.pairs(&[
            prompt_pair("urn:test:c:v1#", "/0"),
            prompt_pair("urn:test:c:v1#", "/1"),
        ]);
        assert_eq!(pairs.len(), 2);
        assert!(std::ptr::eq(
            pairs[0].rule_id().as_ptr(),
            pairs[1].rule_id().as_ptr()
        ));
    }

    #[test]
    fn 文字列で作った組と共有の文字列で作った組は_等しい() {
        let shared: Arc<str> = Arc::from("a");
        let location = Pointer::new("/p").unwrap();
        assert_eq!(
            RulePair::new("a".to_owned(), location.clone()),
            RulePair::new(shared, location)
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
            "properties": {"city": {"x-prompt": {"meaning": "m",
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
            "properties": {"題名": {"x-prompt": {"meaning": "m",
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
            "properties": {"enum": {"x-prompt": {"meaning": "m",
                "rules": [rule("e", &[], &[])]}}}});
        let c = Concrete::new(&root, &[]).unwrap();
        let pairs = [prompt_pair("urn:test:c:v1#/properties/enum", "/enum")];
        assert_eq!(rule_pairs(&c, &pairs), owned(&[("e", "/enum")]));
    }
}
