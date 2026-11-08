//! prompt の作成。具体スキーマの x-prompt（意味 ・ いつ ・ 規則）から、AI に渡す prompt を作る。
//! 形は published-language/prompt.schema.json が決める。文書の内容は貼らず、path で渡す。

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;

use semantic_agent_schema_domain::{
    ContentHash, Document, ErrorCode, Failure, JudgedBy, Path, Pointer, PromptPair, RulePair,
    SchemaDefinition, Verdict, Violation, convention,
};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::request::{
    JudgmentRequest, RuleSection, UpdateRequest, UpdateStep, ViolationText,
};
use crate::ports::{Documents, PromptTexts, Records, Schemas, Validator};
use crate::use_cases::assess::assess;
use crate::use_cases::subschema::{PromptSubschema, Resource, collect, keyword_location};

/// 更新の prompt が、直す対象として持つ違反 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
struct PromptViolation {
    /// 機械的な違反は違反したキーワードの位置、AI の判定の違反は rule の id。
    rule: String,
    instance_location: Pointer,
    /// 違反を判定した者。
    by: JudgedBy,
    reason: String,
    /// 直すのに見る値の位置。AI の判定の違反は、rule の related_fields。機械的な違反は無い。
    related_fields: Vec<Pointer>,
}

/// prompt の中身。作成は、サブスキーマごとの x-prompt と response の形。判定と更新は、AI が読む文字列。
#[derive(Debug, Clone, PartialEq)]
pub enum PromptBody {
    /// 作成：x-prompt を持つサブスキーマすべてと、AI が作って渡すものが従う JSON Schema の中身。
    Generation {
        steps: Vec<PromptSubschema>,
        response_schema: Value,
    },
    /// 判定 ・ 更新：材料を Markdown の文字列にしたもの。
    Text(String),
}

/// AI に作業を依頼する prompt（作成 ・ 更新 ・ 判定）。
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub path: Path,
    /// 判定する文書の内容のハッシュ。判定の prompt だけが持つ。
    pub hash: Option<ContentHash>,
    /// response を渡すコマンド行。
    pub next: String,
    pub body: PromptBody,
}

impl Prompt {
    /// prompt.schema.json に通る JSON の値にする。
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("path".to_owned(), json!(self.path.as_str()));
        if let Some(hash) = &self.hash {
            object.insert("hash".to_owned(), json!(hash.as_str()));
        }
        match &self.body {
            PromptBody::Generation {
                steps,
                response_schema,
            } => {
                object.insert(
                    "steps".to_owned(),
                    Value::Array(steps.iter().map(PromptSubschema::to_json).collect()),
                );
                object.insert("response".to_owned(), response_schema.clone());
            }
            PromptBody::Text(text) => {
                object.insert("text".to_owned(), json!(text));
            }
        }
        object.insert("next".to_owned(), json!(self.next));
        Value::Object(object)
    }
}

/// `$id` が `schema_id` のスキーマと、それが参照する定義。先頭が `schema_id` 自身。
pub(crate) struct Loaded {
    pub resources: Vec<Resource>,
    pub definitions: Vec<SchemaDefinition>,
}

impl Loaded {
    pub(crate) fn load<S: Schemas>(schemas: &S, schema_id: &str) -> Result<Self, Failure> {
        let root = schemas.definition(schema_id)?;
        let definitions = schemas.referenced_definitions(schema_id)?;
        let mut resources = vec![Resource::parse(&root)?];
        for definition in &definitions {
            resources.push(Resource::parse(definition)?);
        }
        Ok(Self {
            resources,
            definitions,
        })
    }

    pub(crate) fn root(&self) -> &Value {
        &self.resources[0].value
    }

    pub(crate) fn subschemas(&self) -> Vec<PromptSubschema> {
        collect(&self.resources)
    }
}

/// 文書の `$schema`（従う具体スキーマの `$id`）。無ければ `schema_not_found`。
pub(crate) fn schema_id_of(path: &Path, content: &[u8]) -> Result<String, Failure> {
    let found = schema_id_in_json(content).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            path.as_str(),
            format!("{path} が JSON として読めない（{error}）"),
            "JSON の文法を直す",
        )
    })?;
    found.ok_or_else(|| {
        Failure::new(
            ErrorCode::SchemaNotFound,
            path.as_str(),
            format!("{path} に文字列の $schema が無く、従う具体スキーマが分からない"),
            "文書の $schema に、従う具体スキーマの $id を書く",
        )
        .with_instance_location(Pointer::from_tokens(["$schema"]))
    })
}

/// JSON の文書のルートにある、文字列の `$schema`。文書全体を木に読まず、`$schema` の値だけを取る
/// （大きい文書でも、メモリは文書の大きさに依らない）。JSON として読めなければ読み取りの失敗、
/// ルートがオブジェクトでない ・ `$schema` が無い ・ 文字列でないときは `None`。
pub fn schema_id_in_json(content: &[u8]) -> Result<Option<String>, serde_json::Error> {
    let SchemaIdOnly(found) = serde_json::from_slice(content)?;
    Ok(found)
}

/// ルートの `$schema` だけを取り、残りは文法だけを確かめて読み捨てる。
struct SchemaIdOnly(Option<String>);

impl<'de> Deserialize<'de> for SchemaIdOnly {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Root;
        impl<'de> Visitor<'de> for Root {
            type Value = SchemaIdOnly;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON の値")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut found = None;
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    if key == "$schema" {
                        // 同じキーが重なれば、後のものが勝つ。
                        found = match map.next_value::<Value>()? {
                            Value::String(text) => Some(text),
                            _ => None,
                        };
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(SchemaIdOnly(found))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(SchemaIdOnly(None))
            }

            fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }

            fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }

            fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }

            fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }

            fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(SchemaIdOnly(None))
            }
        }
        deserializer.deserialize_any(Root)
    }
}

/// 作成の prompt を返すイベント。response は具体スキーマで、参照先の定義を `$defs` に取り込む。
/// steps は、具体スキーマと参照先の定義の x-prompt を持つサブスキーマすべて。
pub fn generation_requested<S: Schemas>(
    schemas: &S,
    path: &Path,
    schema_id: &str,
    next_commands: &NextCommands,
) -> Result<Event, Failure> {
    let loaded = Loaded::load(schemas, schema_id)?;
    let mut response_schema = loaded.root().clone();
    if let Some(object) = response_schema.as_object_mut() {
        let defs = object
            .entry("$defs")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(defs) = defs.as_object_mut() {
            for resource in loaded.resources.iter().skip(1) {
                defs.insert(resource.id.clone(), resource.value.clone());
            }
        }
    }
    Ok(Event::GenerationRequested(Prompt {
        path: path.clone(),
        hash: None,
        next: next_commands.create(path.as_str()),
        body: PromptBody::Generation {
            steps: loaded.subschemas(),
            response_schema,
        },
    }))
}

/// 更新の prompt を返すイベント。文書の x-prompt が当たった値の位置を、直す位置にする。
/// 直す対象の違反（`machine` の機械的な違反と、記録の AI の判定で violated のもの）があれば、
/// その位置だけを直す位置にし、違反の理由を載せる。違反していない位置は入れない。
/// 位置 ・ 違反 ・ rule は、材料（[`UpdateRequest`]）にして、`texts` が text にする。
#[expect(
    clippy::too_many_arguments,
    reason = "port を generics の引数で受ける規則のため、port が増えると引数が増える"
)]
pub fn update_requested<D: Documents, V: Validator, S: Schemas, R: Records, T: PromptTexts>(
    documents: &D,
    validator: &V,
    schemas: &S,
    records: &R,
    texts: &T,
    path: &Path,
    machine: &[Violation],
    next_commands: &NextCommands,
) -> Result<Event, Failure> {
    let content = documents.read(path)?.ok_or_else(|| not_found(path))?;
    let schema_id = schema_id_of(path, &content)?;
    let document = Document::new(path.clone(), content);
    let pairs = validator.evaluate(&schema_id, &document)?;
    let loaded = Loaded::load(schemas, &schema_id)?;
    let all = loaded.subschemas();
    let assessment = assess(validator, schemas, records, &document, &schema_id)?;
    let mut violations: Vec<PromptViolation> = machine
        .iter()
        .map(|violation| PromptViolation {
            rule: violation.keyword_location().to_owned(),
            instance_location: violation.instance_location().clone(),
            by: JudgedBy::Machine,
            reason: violation.message().to_owned(),
            related_fields: Vec::new(),
        })
        .collect();
    // 記録の判定のうち、いまの組に当たって violated のもの。
    let mut judged_violations: Vec<(PromptViolation, String)> = Vec::new();
    for (pair, target) in &assessment.entries {
        let Some(judgment) = assessment.found.get(target) else {
            continue;
        };
        let Some(owner) = all.iter().find(|sub| sub.has_rule(pair.rule_id())) else {
            continue;
        };
        if judgment.verdict() == Verdict::Violated {
            let related_fields = assessment
                .concrete
                .as_ref()
                .and_then(|concrete| concrete.rule(pair.rule_id()))
                .map(|rule| rule.related_fields().to_vec())
                .unwrap_or_default();
            judged_violations.push((
                PromptViolation {
                    rule: pair.rule_id().to_owned(),
                    instance_location: pair.instance_location().clone(),
                    by: judgment.by(),
                    reason: judgment.reason().to_owned(),
                    related_fields,
                },
                owner.keyword_location().to_owned(),
            ));
        }
    }
    let mut steps: Vec<(Pointer, String)> = if violations.is_empty() && judged_violations.is_empty()
    {
        pairs
            .iter()
            .map(|pair| {
                (
                    pair.instance_location().clone(),
                    keyword_location(&schema_id, pair.schema_location()),
                )
            })
            .collect()
    } else {
        // 違反した値は評価で通らないので、x-prompt の組には出ない。違反の位置と、それを含むサブスキーマで指す。
        let mut steps: Vec<(Pointer, String)> = Vec::new();
        for violation in machine {
            let location = violated_location(&schema_id, &pairs, violation);
            if let Some(enclosing) = enclosing_subschema(&all, &location) {
                let step = (violation.instance_location().clone(), enclosing);
                if !steps.contains(&step) {
                    steps.push(step);
                }
            }
        }
        for (violation, owner) in &judged_violations {
            let step = (violation.instance_location.clone(), owner.clone());
            if !steps.contains(&step) {
                steps.push(step);
            }
        }
        steps
    };
    violations.extend(
        judged_violations
            .into_iter()
            .map(|(violation, _)| violation),
    );
    // 評価の順に依らず、値の位置 → サブスキーマの位置の順に並べる。
    steps.sort_by(|a, b| (a.0.as_str(), &a.1).cmp(&(b.0.as_str(), &b.1)));
    let subschemas = referenced(&all, steps.iter().map(|(_, location)| location.as_str()));
    let request = UpdateRequest {
        path: path.as_str().to_owned(),
        next: next_commands.update(path.as_str()),
        example: UpdateRequest::example_of(
            steps.first().map_or("", |(location, _)| location.as_str()),
        ),
        steps: steps
            .iter()
            .map(|(location, keyword)| UpdateStep {
                instance_location: location.as_str().to_owned(),
                meaning: subschemas
                    .iter()
                    .find(|sub| sub.keyword_location() == keyword)
                    .map_or_else(String::new, |sub| sub.meaning().to_owned()),
            })
            .collect(),
        rules: update_rules(&subschemas, &steps, &violations),
        violations: violations.iter().map(violation_text).collect(),
    };
    Ok(Event::UpdateRequested(Prompt {
        path: path.clone(),
        hash: None,
        next: request.next.clone(),
        body: PromptBody::Text(texts.update_request(&request)?),
    }))
}

fn violation_text(violation: &PromptViolation) -> ViolationText {
    ViolationText {
        rule: violation.rule.clone(),
        instance_location: violation.instance_location.as_str().to_owned(),
        by: violation.by.as_str().to_owned(),
        reason: violation.reason.clone(),
        related_fields: violation
            .related_fields
            .iter()
            .map(|field| field.as_str().to_owned())
            .collect(),
    }
}

/// 直すときに守る rule の節。AI の判定の違反があれば、その rule だけ（違反の位置を添える）。
/// 違反が無ければ、直す位置を指すサブスキーマが持つ rule すべて（その位置を添える）。
fn update_rules(
    subschemas: &[PromptSubschema],
    steps: &[(Pointer, String)],
    violations: &[PromptViolation],
) -> Vec<RuleSection> {
    let mut sections: Vec<RuleSection> = Vec::new();
    let mut add = |sub: &PromptSubschema, rule: &Value, location: &Pointer| {
        let id = rule.get("id").and_then(Value::as_str).unwrap_or_default();
        let index = match sections.iter().position(|section| section.id == id) {
            Some(index) => index,
            None => {
                sections.push(RuleSection::from_rule(rule, sub.meaning()));
                sections.len() - 1
            }
        };
        sections[index].add_location(location);
    };
    if violations.is_empty() {
        for (location, keyword) in steps {
            if let Some(sub) = subschemas
                .iter()
                .find(|sub| sub.keyword_location() == keyword)
            {
                sub.rules().iter().for_each(|rule| add(sub, rule, location));
            }
        }
    } else {
        for violation in violations.iter().filter(|v| v.by == JudgedBy::Ai) {
            let found = subschemas
                .iter()
                .find_map(|sub| sub.rule(&violation.rule).map(|rule| (sub, rule)));
            if let Some((sub, rule)) = found {
                add(sub, rule, &violation.instance_location);
            }
        }
    }
    sections
}

/// 違反した値を指すサブスキーマの位置。スキーマの検査の違反は、違反したキーワードの位置。
/// 作法の違反はキーワードを持たないので、評価で通った x-prompt の組のうち、違反した値の位置か、その一番深い親のものにする。
fn violated_location(schema_id: &str, pairs: &[PromptPair], violation: &Violation) -> String {
    if violation.keyword_location() != convention::CONVENTION_RULE {
        return keyword_location(schema_id, violation.keyword_location());
    }
    let at = violation.instance_location().as_str();
    let is_parent = |parent: &str| {
        at == parent
            || at
                .strip_prefix(parent)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    pairs
        .iter()
        .filter(|pair| is_parent(pair.instance_location().as_str()))
        .map(|pair| {
            (
                pair.instance_location().as_str().len(),
                keyword_location(schema_id, pair.schema_location()),
            )
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
        .map_or_else(|| "#".to_owned(), |(_, location)| location)
}

/// `location`（`#` から始まる位置）を含む、x-prompt を持つ最も内側のサブスキーマの位置。
fn enclosing_subschema(all: &[PromptSubschema], location: &str) -> Option<String> {
    let mut candidate = location;
    loop {
        if all.iter().any(|sub| sub.keyword_location() == candidate) {
            return Some(candidate.to_owned());
        }
        candidate = &candidate[..candidate.rfind('/')?];
    }
}

/// 判定の prompt。`unjudged` の組（rule の id と値の位置）を、rule ごとの節にまとめる。
/// 判定する文書の内容のハッシュを写す。組 ・ rule ・ 例は、材料（[`JudgmentRequest`]）にして、`texts` が text にする。
/// `carried` は、判定済みで値が変わらず、記録の判定を引き継いでいる組の数。
pub fn judgment_prompt<T: PromptTexts>(
    texts: &T,
    path: &Path,
    hash: &ContentHash,
    subschemas: &[PromptSubschema],
    unjudged: &[RulePair],
    carried: usize,
    next_commands: &NextCommands,
) -> Result<Prompt, Failure> {
    let mut rules: Vec<RuleSection> = Vec::new();
    // rule の id から節の位置。組ごとに節と rule を探し直さない。
    let mut index_of: HashMap<&str, usize> = HashMap::new();
    // 節ごとに、足した位置。同じ位置を 1 度だけにする判定を、位置の数に依らず一定の時間で行う。
    let mut added: HashSet<(usize, &str)> = HashSet::with_capacity(unjudged.len());
    for pair in unjudged {
        let index = match index_of.get(pair.rule_id()) {
            Some(index) => *index,
            None => {
                let found = subschemas.iter().find_map(|subschema| {
                    subschema
                        .rule(pair.rule_id())
                        .map(|rule| (subschema.meaning(), rule))
                });
                let (meaning, rule) = found.ok_or_else(|| {
                    Failure::new(
                        ErrorCode::ConventionViolation,
                        pair.rule_id(),
                        format!(
                            "rule {} を持つサブスキーマが、具体スキーマに見つからない",
                            pair.rule_id()
                        ),
                        "具体スキーマの x-prompt の rules に、その id の rule を書く",
                    )
                })?;
                let index = match rules
                    .iter()
                    .position(|section| section.id == pair.rule_id())
                {
                    Some(index) => index,
                    None => {
                        rules.push(RuleSection::from_rule(rule, meaning));
                        rules.len() - 1
                    }
                };
                index_of.insert(pair.rule_id(), index);
                index
            }
        };
        let location = pair.instance_location().as_str();
        if added.insert((index, location)) {
            rules[index].locations.push(location.to_owned());
        }
    }
    let next = next_commands.judge(path.as_str());
    let example = unjudged.first().map_or_else(String::new, |pair| {
        JudgmentRequest::example_of(
            hash.as_str(),
            pair.rule_id(),
            pair.instance_location().as_str(),
        )
    });
    let request = JudgmentRequest {
        path: path.as_str().to_owned(),
        hash: hash.as_str().to_owned(),
        next: next.clone(),
        pair_count: unjudged.len(),
        carried,
        rules,
        example,
    };
    Ok(Prompt {
        path: path.clone(),
        hash: Some(hash.clone()),
        next,
        body: PromptBody::Text(texts.judgment_request(&request)?),
    })
}

/// `locations` が指すサブスキーマを、最初に現れた順に 1 回ずつ返す。
fn referenced<'a>(
    all: &[PromptSubschema],
    locations: impl Iterator<Item = &'a str>,
) -> Vec<PromptSubschema> {
    let mut used: Vec<PromptSubschema> = Vec::new();
    for location in locations {
        let known = used
            .iter()
            .any(|subschema| subschema.keyword_location() == location);
        if let (false, Some(found)) = (
            known,
            all.iter()
                .find(|subschema| subschema.keyword_location() == location),
        ) {
            used.push(found.clone());
        }
    }
    used
}

pub(crate) fn not_found(path: &Path) -> Failure {
    Failure::new(
        ErrorCode::FileNotFound,
        path.as_str(),
        format!("{path} の文書が無い"),
        "作成済みの文書の path を指定する。無ければ create で作る",
    )
}

#[cfg(test)]
mod schema_id_tests {
    use super::schema_id_in_json;

    fn scanned(text: &str) -> Option<String> {
        schema_id_in_json(text.as_bytes()).unwrap()
    }

    /// 全体を木に読む方法の答え。
    fn parsed(text: &str) -> Option<String> {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        value
            .get("$schema")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    }

    #[test]
    fn 文書を木に読んだ答えと同じになる() {
        let cases = [
            r#"{"$schema": "urn:a", "items": [1, {"x": [null, true, 1.5]}]}"#,
            r#"{"items": [], "$schema": "urn:b"}"#,
            r#"{"$schema": 1}"#,
            r#"{"$schema": {"a": "urn:c"}}"#,
            r#"{"$schema": "urn:first", "$schema": "urn:last"}"#,
            r#"{"$schema": "urn:d", "$schema": null}"#,
            r#"{"\u0024schema": "urn:escaped"}"#,
            r#"{"nested": {"$schema": "urn:inner"}}"#,
            r#"["$schema"]"#,
            r#""urn:string""#,
            "42",
            "true",
            "null",
            "{}",
            "[]",
        ];
        let differing: Vec<&str> = cases
            .into_iter()
            .filter(|case| scanned(case) != parsed(case))
            .collect();
        assert_eq!(differing, Vec::<&str>::new());
    }

    #[test]
    fn json_として読めなければ_読み取りの失敗を返し_文法の誤りは木に読んだときと同じ文面() {
        let broken = [r#"{"$schema": "urn:a""#, r#"{"a": 1,}"#, "", "{} {}", "[1,"];
        let differing: Vec<&str> = broken
            .into_iter()
            .filter(|text| {
                let scanned = schema_id_in_json(text.as_bytes())
                    .err()
                    .map(|e| e.to_string());
                let parsed = serde_json::from_str::<serde_json::Value>(text)
                    .err()
                    .map(|e| e.to_string());
                scanned.is_none() || scanned != parsed
            })
            .collect();
        assert_eq!(differing, Vec::<&str>::new());
    }
}
