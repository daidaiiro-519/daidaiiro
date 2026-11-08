//! スキーマの検査（outbound）。`Validator` と `Schemas` の実装。
//! 埋め込んだ公開された言葉（published-language/）と、指定ディレクトリの具体スキーマ ・ 共有の定義を
//! jsonschema の Registry に登録し、`$id` で引く。

mod messages;
mod walk;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path as FsPath;
use std::sync::Arc;

use jsonschema::{Registry, Resource, uri};
use semantic_agent_schema_application::ports::{Schemas, Validator};
use semantic_agent_schema_domain::{
    Document, ErrorCode, Failure, Pointer, PromptPair, SchemaDefinition, Violation,
};
use serde_json::Value;

use crate::outbound::published_language;

/// JSON Schema 自身が公開するメタスキーマの `$id` の接頭辞。
const STANDARD_METASCHEMA_PREFIX: &str = "https://json-schema.org/";

/// x-prompt を持つ Concrete が宣言する語彙。
const VOCABULARY_NAME: &str = "vocabulary";

/// Registry に登録したスキーマの一式。
pub struct SchemaCheck {
    registry: Registry<'static>,
    vocabulary: String,
}

impl SchemaCheck {
    /// 埋め込んだスキーマと、`sources`（名前と JSON の文字列の組）のスキーマを登録する。
    /// 名前はエラーの path に使う。`$id` が重なる、または `$id` が無ければ失敗する。
    pub fn new(sources: Vec<(String, String)>) -> Result<Self, Failure> {
        let mut schemas: BTreeMap<String, Value> = BTreeMap::new();
        for name in published_language::schema_names() {
            let text = published_language::schema_by_name(name).unwrap_or("");
            insert(&mut schemas, name, text)?;
        }
        for (name, text) in &sources {
            insert(&mut schemas, name, text)?;
        }
        let registry = Registry::new()
            .extend(
                schemas
                    .into_iter()
                    .map(|(id, schema)| (id, Resource::from_contents(schema))),
            )
            .and_then(|builder| builder.prepare())
            .map_err(|error| {
                Failure::new(
                    ErrorCode::SchemaViolation,
                    "",
                    format!("スキーマを登録できない（{error}）"),
                    "スキーマの $id と $schema を直す",
                )
            })?;
        let vocabulary = published_language::id_by_name(VOCABULARY_NAME)
            .unwrap_or("")
            .to_owned();
        Ok(Self {
            registry,
            vocabulary,
        })
    }

    /// `directory` 直下の `*.json` を、具体スキーマと共有の定義として登録する。
    pub fn from_directory(directory: &FsPath) -> Result<Self, Failure> {
        Self::from_directories(&[directory])
    }

    /// 複数のディレクトリ直下の `*.json` を、具体スキーマと共有の定義として登録する。
    /// ディレクトリをまたいで `$id` が重なれば `schema_duplicate`。
    pub fn from_directories(directories: &[&FsPath]) -> Result<Self, Failure> {
        let mut sources = Vec::new();
        for directory in directories {
            sources.extend(read_sources(directory)?);
        }
        sources.sort();
        Self::new(sources)
    }

    fn schema(&self, schema_id: &str) -> Result<&Value, Failure> {
        let not_found = || {
            Failure::new(
                ErrorCode::SchemaNotFound,
                schema_id,
                format!("$id が {schema_id} のスキーマが無い"),
                "--schemas のディレクトリに、その $id のスキーマを置く",
            )
        };
        if !self.registry.contains_resource(schema_id) {
            return Err(not_found());
        }
        let base = uri::from_str(schema_id).map_err(|_| not_found())?;
        let resolved = self
            .registry
            .resolver(base)
            .lookup(schema_id)
            .map_err(|_| not_found())?;
        Ok(resolved.contents())
    }

    fn validator(&self, schema_id: &str) -> Result<jsonschema::Validator, Failure> {
        let schema = self.schema(schema_id)?;
        walk::reject_reference_cycles(&self.registry, schema_id)?;
        jsonschema::options()
            .with_registry(&self.registry)
            .with_vocabulary(&self.vocabulary)
            .should_validate_formats(true)
            .build(schema)
            .map_err(|error| {
                Failure::new(
                    ErrorCode::SchemaViolation,
                    schema_id,
                    format!("{schema_id} をスキーマとして組めない（{error}）"),
                    "スキーマを、Abstract の決まりと JSON Schema の文法に合うように直す",
                )
            })
    }
}

/// `directory` 直下の `*.json` の（名前, 内容）の組。
fn read_sources(directory: &FsPath) -> Result<Vec<(String, String)>, Failure> {
    let unreadable = |error: std::io::Error| {
        Failure::new(
            ErrorCode::FileNotFound,
            &directory.display().to_string(),
            format!("{} を読めない（{error}）", directory.display()),
            "--schemas に、スキーマを置いたディレクトリを指定する",
        )
    };
    let mut sources = Vec::new();
    for entry in fs::read_dir(directory).map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let text = fs::read_to_string(&path).map_err(unreadable)?;
            sources.push((path.display().to_string(), text));
        }
    }
    Ok(sources)
}

fn insert(schemas: &mut BTreeMap<String, Value>, name: &str, text: &str) -> Result<(), Failure> {
    let schema: Value = serde_json::from_str(text).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            name,
            format!("{name} が JSON として読めない（{error}）"),
            "JSON の文法を直す",
        )
    })?;
    let id = schema
        .get("$id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::SchemaViolation,
                name,
                format!("{name} に文字列の $id が無い"),
                "ルートに $id を書く",
            )
        })?
        .to_owned();
    if schemas.contains_key(&id) {
        return Err(Failure::new(
            ErrorCode::SchemaDuplicate,
            name,
            format!("$id {id} のスキーマが 2 つ以上ある（{name}）"),
            "同じ $id のスキーマを 1 つにする",
        ));
    }
    schemas.insert(id, schema);
    Ok(())
}

impl Validator for SchemaCheck {
    fn check(&self, schema_id: &str, document: &Document) -> Result<Vec<Violation>, Failure> {
        let validator = self.validator(schema_id)?;
        let instance = document.json()?;
        // 適合する文書は違反が無い。違反の位置と文面を作る評価は、違反があるときだけ行う。
        if validator.is_valid(&instance) {
            return Ok(Vec::new());
        }
        let evaluation = validator.evaluate(&instance);
        let mut violations: Vec<Violation> = Vec::new();
        for entry in evaluation.iter_errors() {
            let rule = self.rule_value(entry.schema_location);
            let message = messages::describe(
                entry.error.keyword(),
                entry.error.message(),
                instance.pointer(entry.instance_location.as_str()),
                rule,
            );
            let message = match self.description_near(entry.schema_location) {
                Some(description) => format!("{message}（{description}）"),
                None => message,
            };
            let violation = Violation::new(
                Pointer::new(entry.instance_location.as_str())?,
                entry.schema_location.to_owned(),
                message,
            );
            // required は欠けた名前ごとに 1 件出る。文面は欠けた名前を全部書くので、同じ文面は 1 件にする。
            if !violations.contains(&violation) {
                violations.push(violation);
            }
        }
        Ok(violations)
    }

    fn evaluate(&self, schema_id: &str, document: &Document) -> Result<Vec<PromptPair>, Failure> {
        let validator = self.validator(schema_id)?;
        let instance = document.json()?;
        let evaluation = validator.evaluate(&instance);
        // 評価の結果は値を借りない。組を取り出す間は、値の木を持たない。
        drop(instance);
        document.release_json();
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        // x-prompt の位置は、数が少なく、同じ位置の組が大量にある。文字列を 1 つにして共有する。
        let mut locations: HashMap<&str, Arc<str>> = HashMap::new();
        let mut pairs = Vec::new();
        for entry in evaluation.iter_annotations() {
            if entry.annotations.value().get("x-prompt").is_none() {
                continue;
            }
            let instance_location = entry.instance_location.as_str();
            if seen.insert((entry.schema_location, instance_location)) {
                let schema_location = locations
                    .entry(entry.schema_location)
                    .or_insert_with(|| Arc::from(entry.schema_location));
                pairs.push(PromptPair::new(
                    Arc::clone(schema_location),
                    Pointer::new(instance_location)?,
                ));
            }
        }
        Ok(pairs)
    }
}

impl SchemaCheck {
    /// キーワードの位置（`$id#/…`）にあるスキーマの値。
    fn rule_value(&self, keyword_location: &str) -> Option<&Value> {
        let base = uri::from_str(keyword_location.split('#').next()?).ok()?;
        self.registry
            .resolver(base)
            .lookup(keyword_location)
            .ok()
            .map(|resolved| resolved.contents())
    }
}

/// 名前や番号で子のサブスキーマを持つキーワード。この下のサブスキーマは、別の値か、別の定義を指す。
const VALUE_CONTAINERS: [&str; 4] = ["properties", "patternProperties", "prefixItems", "$defs"];

/// 値の中へ下りる、サブスキーマ 1 つを取るキーワード。
const VALUE_KEYWORDS: [&str; 6] = [
    "items",
    "additionalProperties",
    "unevaluatedProperties",
    "unevaluatedItems",
    "contains",
    "propertyNames",
];

/// 同じ値に当たる枝を並べる入れ物。この下のサブスキーマは、同じ値を指す。
const BRANCH_CONTAINERS: [&str; 4] = ["allOf", "anyOf", "oneOf", "dependentSchemas"];

impl SchemaCheck {
    /// 違反したキーワードのサブスキーマから上へたどって、最も近い description（スキーマの作者が書いた説明）。
    /// たどるのは、同じ値に当たる枝（allOf ・ anyOf ・ oneOf ・ if ・ then ・ else ・ not の中）だけである。
    /// 親の値へ上がると、別の値の説明になるので、そこで止める。
    fn description_near(&self, keyword_location: &str) -> Option<String> {
        let (resource, fragment) = keyword_location.split_once('#')?;
        let mut tokens: Vec<&str> = fragment.split('/').skip(1).collect();
        tokens.pop();
        loop {
            let location = format!(
                "{resource}#{}",
                tokens.iter().map(|t| format!("/{t}")).collect::<String>()
            );
            let described = self
                .rule_value(&location)
                .and_then(|node| node.get("description"))
                .and_then(Value::as_str);
            if let Some(description) = described {
                return Some(description.to_owned());
            }
            let last = tokens.pop()?;
            if !ascend(&mut tokens, last) {
                return None;
            }
        }
    }
}

/// `tokens` の最後の `last` を外して、同じ値のサブスキーマへ上がれるか。上がれないときは `false`。
fn ascend(tokens: &mut Vec<&str>, last: &str) -> bool {
    match tokens.last().copied() {
        Some(container) if VALUE_CONTAINERS.contains(&container) => false,
        Some(container) if BRANCH_CONTAINERS.contains(&container) => {
            tokens.pop();
            true
        }
        _ => !VALUE_KEYWORDS.contains(&last),
    }
}

impl Schemas for SchemaCheck {
    fn definition(&self, schema_id: &str) -> Result<SchemaDefinition, Failure> {
        let schema = self.schema(schema_id)?;
        Ok(SchemaDefinition::new(
            schema_id.to_owned(),
            schema.to_string(),
        ))
    }

    fn referenced_definitions(&self, schema_id: &str) -> Result<Vec<SchemaDefinition>, Failure> {
        let mut visited: HashSet<String> = HashSet::from([schema_id.to_owned()]);
        let mut queue = vec![schema_id.to_owned()];
        let mut definitions = Vec::new();
        while let Some(current) = queue.pop() {
            let schema = self.schema(&current)?;
            for node in walk::schema_nodes(schema) {
                let Some(reference) = walk::reference_of(node) else {
                    continue;
                };
                let target = walk::resource_part(reference);
                // JSON Schema の標準のメタスキーマ（相対 $ref で他の resource につながる）は、定義として取り込まない。
                if target.is_empty()
                    || target.starts_with(STANDARD_METASCHEMA_PREFIX)
                    || !visited.insert(target.to_owned())
                {
                    continue;
                }
                let content = self.schema(target)?;
                definitions.push(SchemaDefinition::new(
                    target.to_owned(),
                    content.to_string(),
                ));
                queue.push(target.to_owned());
            }
        }
        Ok(definitions)
    }
}
