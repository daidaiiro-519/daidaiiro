//! prompt の作成。具体スキーマの x-prompt（意味 ・ いつ ・ 規則）から、AI に渡す prompt を作る。
//! 形は published-language/prompt.schema.json が決める。文書の内容は貼らず、path で渡す。

use semantic_agent_schema_domain::{
    ContentHash, Document, ErrorCode, Failure, Path, Pointer, PromptPair, RulePair,
    SchemaDefinition, Violation, convention, ids,
};
use serde_json::{Map, Value, json};

use crate::event::Event;
use crate::next_commands::NextCommands;
use crate::ports::{Documents, Schemas, Validator};
use crate::subschema::{PromptSubschema, Resource, collect, keyword_location};

/// prompt の step。作業の対象 1 件。
#[derive(Debug, Clone, PartialEq)]
pub enum PromptStep {
    /// 作成：サブスキーマ 1 件。
    Create(PromptSubschema),
    /// 更新：値の位置と、それを指すサブスキーマの位置。
    Update {
        instance_location: Pointer,
        keyword_location: String,
    },
    /// 判定：値の位置とサブスキーマの位置に、判定する rule の id を足したもの。
    Judge {
        instance_location: Pointer,
        keyword_location: String,
        rule: String,
    },
}

impl PromptStep {
    fn to_json(&self) -> Value {
        match self {
            PromptStep::Create(subschema) => subschema.to_json(),
            PromptStep::Update {
                instance_location,
                keyword_location,
            } => json!({
                "instanceLocation": instance_location.as_str(),
                "keywordLocation": keyword_location,
            }),
            PromptStep::Judge {
                instance_location,
                keyword_location,
                rule,
            } => json!({
                "instanceLocation": instance_location.as_str(),
                "keywordLocation": keyword_location,
                "rule": rule,
            }),
        }
    }
}

/// 更新の prompt が、直す対象として持つ違反 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptViolation {
    /// 違反したキーワードの位置。
    pub keyword_location: String,
    pub instance_location: Pointer,
    pub reason: String,
}

/// AI に作業を依頼する prompt（作成 ・ 更新 ・ 判定）。
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub path: Path,
    pub instruction: Option<String>,
    /// 判定する文書の内容のハッシュ。
    pub hash: Option<ContentHash>,
    pub steps: Vec<PromptStep>,
    /// 更新と判定で、steps が keywordLocation で指すサブスキーマ。
    pub subschemas: Vec<PromptSubschema>,
    pub violations: Vec<PromptViolation>,
    /// AI が作って渡すものが従う JSON Schema の中身。
    pub response_schema: Value,
    /// response を渡すコマンド行。
    pub next: String,
}

impl Prompt {
    /// prompt.schema.json に通る JSON の値にする。
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("path".to_owned(), json!(self.path.as_str()));
        if let Some(instruction) = &self.instruction {
            object.insert("instruction".to_owned(), json!(instruction));
        }
        if let Some(hash) = &self.hash {
            object.insert("hash".to_owned(), json!(hash.as_str()));
        }
        object.insert(
            "steps".to_owned(),
            Value::Array(self.steps.iter().map(PromptStep::to_json).collect()),
        );
        if !self.subschemas.is_empty() {
            object.insert(
                "subschemas".to_owned(),
                Value::Array(
                    self.subschemas
                        .iter()
                        .map(PromptSubschema::to_json)
                        .collect(),
                ),
            );
        }
        if !self.violations.is_empty() {
            let violations: Vec<Value> = self
                .violations
                .iter()
                .map(|violation| {
                    json!({
                        "rule": violation.keyword_location,
                        "instanceLocation": violation.instance_location.as_str(),
                        "verdict": "violated",
                        "by": "machine",
                        "reason": violation.reason,
                    })
                })
                .collect();
            object.insert("violations".to_owned(), Value::Array(violations));
        }
        object.insert("response".to_owned(), self.response_schema.clone());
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
    let value: Value = serde_json::from_slice(content).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            path.as_str(),
            format!("{path} が JSON として読めない（{error}）"),
            "JSON の文法を直す",
        )
    })?;
    value
        .get("$schema")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::SchemaNotFound,
                path.as_str(),
                format!("{path} に文字列の $schema が無く、従う具体スキーマが分からない"),
                "文書の $schema に、従う具体スキーマの $id を書く",
            )
            .with_instance_location(Pointer::from_tokens(["$schema"]))
        })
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
        instruction: None,
        hash: None,
        steps: loaded
            .subschemas()
            .into_iter()
            .map(PromptStep::Create)
            .collect(),
        subschemas: Vec::new(),
        violations: Vec::new(),
        response_schema,
        next: next_commands.create(path.as_str()),
    }))
}

/// 更新の prompt を返すイベント。文書の x-prompt が当たった値の位置を steps にし、
/// 指すサブスキーマを subschemas に 1 回ずつ置く。`violations` があれば、その位置だけを steps にする。
pub fn update_requested<D: Documents, V: Validator, S: Schemas>(
    documents: &D,
    validator: &V,
    schemas: &S,
    path: &Path,
    violations: &[Violation],
    next_commands: &NextCommands,
) -> Result<Event, Failure> {
    let content = documents.read(path)?.ok_or_else(|| not_found(path))?;
    let schema_id = schema_id_of(path, &content)?;
    let document = Document::new(path.clone(), content);
    let pairs = validator.evaluate(&schema_id, &document)?;
    let loaded = Loaded::load(schemas, &schema_id)?;
    let all = loaded.subschemas();
    let mut steps: Vec<(Pointer, String)> = if violations.is_empty() {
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
        for violation in violations {
            let location = violated_location(&schema_id, &pairs, violation);
            if let Some(enclosing) = enclosing_subschema(&all, &location) {
                let step = (violation.instance_location().clone(), enclosing);
                if !steps.contains(&step) {
                    steps.push(step);
                }
            }
        }
        steps
    };
    // 評価の順に依らず、値の位置 → サブスキーマの位置の順に並べる。
    steps.sort_by(|a, b| (a.0.as_str(), &a.1).cmp(&(b.0.as_str(), &b.1)));
    let subschemas = referenced(&all, steps.iter().map(|(_, location)| location.as_str()));
    let patch = schemas.definition(ids::PATCH)?;
    let response_schema = Resource::parse(&patch)?.value;
    let instruction = if violations.is_empty() {
        "path のファイルを読み、steps の instanceLocation の値を、keywordLocation で subschemas から引く x-prompt に従って直す。x-prompt を満たす JSON Patch を response の形で作り、next を実行する"
    } else {
        "path のファイルを読み、violations の reason に従って、steps の instanceLocation の値を直す。keywordLocation で subschemas から引く x-prompt を満たす JSON Patch を response の形で作り、next を実行する"
    };
    Ok(Event::UpdateRequested(Prompt {
        path: path.clone(),
        instruction: Some(instruction.to_owned()),
        hash: None,
        steps: steps
            .into_iter()
            .map(|(instance_location, keyword_location)| PromptStep::Update {
                instance_location,
                keyword_location,
            })
            .collect(),
        subschemas,
        violations: violations
            .iter()
            .map(|violation| PromptViolation {
                keyword_location: violation.keyword_location().to_owned(),
                instance_location: violation.instance_location().clone(),
                reason: violation.message().to_owned(),
            })
            .collect(),
        response_schema,
        next: next_commands.update(path.as_str()),
    }))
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

/// 判定の prompt。`unjudged` の組（rule の id と値の位置）ごとに step を 1 つ持つ。
/// 判定する文書の内容のハッシュを写す。response は judgment-response のスキーマ。
pub fn judgment_prompt<S: Schemas>(
    schemas: &S,
    path: &Path,
    hash: &ContentHash,
    subschemas: &[PromptSubschema],
    unjudged: &[RulePair],
    next_commands: &NextCommands,
) -> Result<Prompt, Failure> {
    let steps = unjudged
        .iter()
        .map(|pair| {
            let owner = subschemas
                .iter()
                .find(|subschema| subschema.has_rule(pair.rule_id()))
                .ok_or_else(|| {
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
            Ok(PromptStep::Judge {
                instance_location: pair.instance_location().clone(),
                keyword_location: owner.keyword_location().to_owned(),
                rule: pair.rule_id().to_owned(),
            })
        })
        .collect::<Result<Vec<PromptStep>, Failure>>()?;
    let used = referenced(
        subschemas,
        steps.iter().filter_map(|step| match step {
            PromptStep::Judge {
                keyword_location, ..
            } => Some(keyword_location.as_str()),
            PromptStep::Create(_) | PromptStep::Update { .. } => None,
        }),
    );
    let response_schema = Resource::parse(&schemas.definition(ids::JUDGMENT_RESPONSE)?)?.value;
    Ok(Prompt {
        path: path.clone(),
        instruction: Some(
            "path のファイルを読み、steps の rule と instanceLocation の組ごとに、keywordLocation で subschemas から引く x-prompt の rules の check に照らして判定する。hash を写し、組ごとに judgment を 1 つ持つ response を作り、next を実行する"
                .to_owned(),
        ),
        hash: Some(hash.clone()),
        steps,
        subschemas: used,
        violations: Vec::new(),
        response_schema,
        next: next_commands.judge(path.as_str()),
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
