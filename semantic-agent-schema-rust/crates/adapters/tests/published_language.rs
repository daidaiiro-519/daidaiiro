//! 公開された言葉（ワークスペースの根の published-language/）のスキーマを検査する試験。
//! 検査の関数は、問題の一覧を返す。空なら通る。壊した写しに当てて、問題が出ることも確かめる。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::{Registry, Resource, uri};
use serde_json::{Value, json};

const ABSTRACT: &str = "urn:semantic-agent-schema:abstract:v1";
const SHARED_DEFINITIONS: &str = "urn:semantic-agent-schema:shared-definitions:v1";

/// x-prompt を課す、データのスキーマ。
const WITH_X_PROMPT: [&str; 8] = [
    "arguments",
    "design-system",
    "design-tokens",
    "event",
    "judgment-response",
    "patch",
    "prompt",
    "search-response",
];

/// 拡張項目を定義する側のスキーマ。値を書く所に x-prompt を課す対象ではない。
const DEFINING: [&str; 4] = ["abstract", "dialect", "shared-definitions", "vocabulary"];

/// 名前（ファイル名の *.schema.json の手前）から、スキーマ本体へ。
struct Schemas(BTreeMap<String, Value>);

fn published_language_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../published-language")
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn ids() -> BTreeMap<String, String> {
    let ids = read_json(&published_language_dir().join("ids.json"));
    ids.as_object()
        .unwrap()
        .iter()
        .map(|(name, id)| (name.clone(), id.as_str().unwrap().to_owned()))
        .collect()
}

fn load() -> Schemas {
    let dir = published_language_dir();
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(name) = file_name.strip_suffix(".schema.json") {
            files.insert(name.to_owned(), read_json(&path));
        }
    }
    Schemas(files)
}

fn id_of(schema: &Value) -> &str {
    schema["$id"].as_str().unwrap_or("")
}

fn registry(schemas: &Schemas) -> Registry<'static> {
    let pairs = schemas.0.values().map(|schema| {
        (
            id_of(schema).to_owned(),
            Resource::from_contents(schema.clone()),
        )
    });
    Registry::new().extend(pairs).unwrap().prepare().unwrap()
}

// ---- (i) メタスキーマに照らして有効 ----

/// 2020-12 のメタスキーマ（`$schema` が別のメタスキーマなら、それ）に照らして無効なスキーマの名前と理由。
fn meta_schema_problems(schemas: &Schemas) -> Vec<String> {
    let registry = registry(schemas);
    schemas
        .0
        .iter()
        .filter_map(|(name, schema)| {
            jsonschema::meta::options()
                .with_registry(&registry)
                .validate(schema)
                .err()
                .map(|error| format!("{name}: {error}"))
        })
        .collect()
}

// ---- (ii) $ref の解決 ----

/// スキーマのどこかに書かれた `$ref` の文字列。値が文字列のものだけ（properties の `$ref` という名前は除く）。
fn collect_refs(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(reference) = map.get("$ref").and_then(Value::as_str) {
                found.push(reference.to_owned());
            }
            map.values().for_each(|child| collect_refs(child, found));
        }
        Value::Array(items) => items.iter().for_each(|child| collect_refs(child, found)),
        _ => {}
    }
}

/// 解決できない `$ref` を、`名前: 参照` で返す。
fn unresolved_refs(schemas: &Schemas) -> Vec<String> {
    let registry = registry(schemas);
    let mut problems = Vec::new();
    for (name, schema) in &schemas.0 {
        let mut refs = Vec::new();
        collect_refs(schema, &mut refs);
        let resolver = registry.resolver(uri::from_str(id_of(schema)).unwrap());
        problems.extend(
            refs.into_iter()
                .filter(|reference| resolver.lookup(reference).is_err())
                .map(|reference| format!("{name}: {reference}")),
        );
    }
    problems
}

// ---- (iii) $id ----

fn id_problems(schemas: &Schemas, ids: &BTreeMap<String, String>) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, schema) in &schemas.0 {
        let expected = ids.get(name).map_or("(ids.json に無い)", String::as_str);
        let actual = id_of(schema);
        let pattern = format!("urn:semantic-agent-schema:{name}:v1");
        if actual != expected || expected != pattern {
            problems.push(format!(
                "{name}: $id {actual} / ids.json {expected} / 形 {pattern}"
            ));
        }
    }
    let unique: BTreeSet<&str> = schemas.0.values().map(id_of).collect();
    if unique.len() != schemas.0.len() {
        problems.push("$id が重なっている".to_owned());
    }
    let missing_files: Vec<_> = ids
        .keys()
        .filter(|name| !schemas.0.contains_key(*name))
        .collect();
    problems.extend(
        missing_files
            .iter()
            .map(|name| format!("{name}: ids.json にあるがファイルが無い")),
    );
    problems
}

// ---- (iv) x-prompt の欠け ----

/// const か、要素1つの enum だけで値が決まる所は、x-prompt を省ける。
fn value_is_fixed(schema: &Value) -> bool {
    schema.get("const").is_some()
        || schema
            .get("enum")
            .and_then(Value::as_array)
            .is_some_and(|values| values.len() <= 1)
}

/// 値を書く所（properties と $defs の値）で x-prompt が無い位置。true は x-prompt を持てないので欠けにする。false は、その位置に値を書かせない印なので欠けにしない。
/// if ・ not ・ contains ・ propertyNames の中は、値を書く所でないので見ない。
fn x_prompt_gaps(schema: &Value, pointer: &str, needs: bool, gaps: &mut Vec<String>) {
    if needs && schema == &Value::Bool(true) {
        gaps.push(pointer.to_owned());
    }
    let Some(map) = schema.as_object() else {
        return;
    };
    if needs && !value_is_fixed(schema) && !map.contains_key("x-prompt") {
        gaps.push(pointer.to_owned());
    }
    for keyword in [
        "properties",
        "patternProperties",
        "$defs",
        "dependentSchemas",
    ] {
        let writes_value = keyword == "properties" || keyword == "$defs";
        let children = map.get(keyword).and_then(Value::as_object);
        for (name, child) in children.into_iter().flatten() {
            x_prompt_gaps(
                child,
                &format!("{pointer}/{keyword}/{name}"),
                writes_value,
                gaps,
            );
        }
    }
    for keyword in [
        "additionalProperties",
        "unevaluatedProperties",
        "items",
        "unevaluatedItems",
        "then",
        "else",
    ] {
        if let Some(child) = map.get(keyword) {
            x_prompt_gaps(child, &format!("{pointer}/{keyword}"), false, gaps);
        }
    }
    for keyword in ["allOf", "anyOf", "oneOf", "prefixItems"] {
        let children = map.get(keyword).and_then(Value::as_array);
        for (index, child) in children.into_iter().flatten().enumerate() {
            x_prompt_gaps(child, &format!("{pointer}/{keyword}/{index}"), false, gaps);
        }
    }
}

fn x_prompt_problems(schemas: &Schemas) -> Vec<String> {
    let mut problems = Vec::new();
    for name in WITH_X_PROMPT {
        let schema = &schemas.0[name];
        let mut gaps = Vec::new();
        x_prompt_gaps(schema, "", false, &mut gaps);
        problems.extend(gaps.into_iter().map(|gap| format!("{name}: {gap}")));
        if schema.get("x-prompt").is_none() {
            problems.push(format!("{name}: ルートに x-prompt が無い"));
        }
    }
    problems
}

fn unclassified(schemas: &Schemas) -> Vec<String> {
    schemas
        .0
        .keys()
        .filter(|name| {
            !WITH_X_PROMPT.contains(&name.as_str()) && !DEFINING.contains(&name.as_str())
        })
        .cloned()
        .collect()
}

// ---- Abstract と共有の定義のメタスキーマが、書かれたスキーマを検査する ----

fn validator_of(schemas: &Schemas, name: &str) -> jsonschema::Validator {
    let registry = registry(schemas);
    jsonschema::options()
        .with_registry(&registry)
        .build(&schemas.0[name])
        .unwrap()
}

fn x_prompt(meaning: &str) -> Value {
    json!({"meaning": meaning, "when": "試験で使うとき", "rules": []})
}

/// Abstract を満たす最小の Concrete。`extra` のキーを足して使う。
fn concrete(extra: Value) -> Value {
    let mut base = json!({
        "$schema": ABSTRACT,
        "$id": "urn:example:note:v1",
        "type": "object",
        "required": ["$schema", "title"],
        "additionalProperties": false,
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"type": "string", "x-prompt": x_prompt("題名")}
        },
        "x-prompt": x_prompt("メモ")
    });
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn shared_definitions(extra: Value) -> Value {
    let mut base = json!({
        "$schema": SHARED_DEFINITIONS,
        "$id": "urn:example:shared:v1",
        "$defs": {
            "money": {
                "type": "string",
                "x-prompt": x_prompt("金額")
            }
        }
    });
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn accepts_concrete(concrete: &Value) -> bool {
    validator_of(&load(), "abstract").is_valid(concrete)
}

fn accepts_shared(shared: &Value) -> bool {
    validator_of(&load(), "shared-definitions").is_valid(shared)
}

/// 壊した写し。`name` のスキーマを `change` で書き換える。
fn broken(name: &str, change: impl FnOnce(&mut Value)) -> Schemas {
    let mut schemas = load();
    change(schemas.0.get_mut(name).unwrap());
    schemas
}

// ======== 試験 ========

#[test]
fn 全スキーマがメタスキーマに照らして有効() {
    assert_eq!(meta_schema_problems(&load()), Vec::<String>::new());
}

#[test]
fn 全スキーマの_ref_が解決する() {
    assert_eq!(unresolved_refs(&load()), Vec::<String>::new());
}

#[test]
fn 全スキーマの_id_が_ids_json_と一致し重ならない() {
    assert_eq!(id_problems(&load(), &ids()), Vec::<String>::new());
}

#[test]
fn x_prompt_を課す所に欠けが無い() {
    assert_eq!(x_prompt_problems(&load()), Vec::<String>::new());
}

#[test]
fn 全スキーマが_x_prompt_を課す側か定義する側のどちらかに分類されている() {
    assert_eq!(unclassified(&load()), Vec::<String>::new());
}

#[test]
fn ids_json_の件数はスキーマのファイルの件数と同じ() {
    assert_eq!(ids().len(), load().0.len());
}

// ---- 壊した写しで、検査が落ちることを確かめる ----

#[test]
fn x_prompt_を1か所消すと欠けが見つかる() {
    let schemas = broken("event", |event| {
        event["$defs"]["created"]["properties"]["id"]
            .as_object_mut()
            .unwrap()
            .remove("x-prompt");
    });
    assert_eq!(
        x_prompt_problems(&schemas),
        vec!["event: /$defs/created/properties/id".to_owned()]
    );
}

#[test]
fn 定義の値の_x_prompt_を消すと欠けが見つかる() {
    let schemas = broken("design-tokens", |tokens| {
        tokens["$defs"]["group"]
            .as_object_mut()
            .unwrap()
            .remove("x-prompt");
    });
    assert_eq!(
        x_prompt_problems(&schemas),
        vec!["design-tokens: /$defs/group".to_owned()]
    );
}

#[test]
fn id_を1つ変えると不一致が見つかる() {
    let schemas = broken("patch", |patch| {
        patch["$id"] = json!("urn:semantic-agent-schema:patch:v2");
    });
    let problems = id_problems(&schemas, &ids());
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn id_を重ねると重なりが見つかる() {
    let schemas = broken("patch", |patch| {
        patch["$id"] = json!("urn:semantic-agent-schema:search-response:v1");
    });
    assert!(id_problems(&schemas, &ids()).contains(&"$id が重なっている".to_owned()));
}

#[test]
fn ref_の先を存在しない名前にすると解決できない参照が見つかる() {
    let schemas = broken("patch", |patch| {
        patch["items"]["properties"]["path"]["$ref"] = json!("#/$defs/nothing");
    });
    assert_eq!(
        unresolved_refs(&schemas),
        vec!["patch: #/$defs/nothing".to_owned()]
    );
}

#[test]
fn 文法として不正なキーワードの値を足すとメタスキーマの検査が落ちる() {
    let schemas = broken("patch", |patch| {
        patch["type"] = json!(5);
    });
    let problems = meta_schema_problems(&schemas);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

// ---- Abstract が Concrete に課す決まり ----

#[test]
fn 最小の_concrete_は_abstract_が受け入れる() {
    assert!(accepts_concrete(&concrete(json!({}))));
}

#[test]
fn 同じファイルの_defs_への_ref_は受け入れる() {
    let with_ref = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$ref": "#/$defs/title", "x-prompt": x_prompt("題名")}
        },
        "$defs": {"title": {"type": "string", "x-prompt": x_prompt("題名の定義")}}
    }));
    assert!(accepts_concrete(&with_ref));
}

#[test]
fn 共有の定義への_ref_は受け入れる() {
    let with_ref = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$ref": "urn:example:shared:v1#/$defs/money", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(accepts_concrete(&with_ref));
}

#[test]
fn defs_以外を指す_ref_は拒否する() {
    let with_ref = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$ref": "#/properties/other", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_ref));
}

#[test]
fn 別のファイル全体への_ref_は拒否する() {
    let with_ref = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$ref": "urn:example:shared:v1", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_ref));
}

#[test]
fn dynamic_ref_は拒否する() {
    let with_keyword = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$dynamicRef": "#node", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_keyword));
}

#[test]
fn dynamic_anchor_は拒否する() {
    let with_keyword = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"type": "string", "$dynamicAnchor": "node", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_keyword));
}

#[test]
fn recursive_ref_は拒否する() {
    let with_keyword = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"$recursiveRef": "#", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_keyword));
}

#[test]
fn anchor_は拒否する() {
    let with_keyword = concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"type": "string", "$anchor": "title", "x-prompt": x_prompt("題名")}
        }
    }));
    assert!(!accepts_concrete(&with_keyword));
}

#[test]
fn defs_の値に_x_prompt_が無い_concrete_は拒否する() {
    let without = concrete(json!({
        "$defs": {"title": {"type": "string"}}
    }));
    assert!(!accepts_concrete(&without));
}

// ---- 共有の定義のメタスキーマ ----

#[test]
fn 共有の定義の最小のファイルは受け入れる() {
    assert!(accepts_shared(&shared_definitions(json!({}))));
}

#[test]
fn 共有の定義のルートに_x_prompt_を書くと拒否する() {
    let with_root = shared_definitions(json!({"x-prompt": x_prompt("共有")}));
    assert!(!accepts_shared(&with_root));
}

#[test]
fn 共有の定義の値に_x_prompt_が無いと拒否する() {
    let without = shared_definitions(json!({"$defs": {"money": {"type": "string"}}}));
    assert!(!accepts_shared(&without));
}

#[test]
fn 共有の定義の_defs_が無いと拒否する() {
    let mut without = shared_definitions(json!({}));
    without.as_object_mut().unwrap().remove("$defs");
    assert!(!accepts_shared(&without));
}

#[test]
fn 共有の定義が_dynamic_ref_を使うと拒否する() {
    let with_keyword = shared_definitions(json!({
        "$defs": {"money": {"$dynamicRef": "#node", "x-prompt": x_prompt("金額")}}
    }));
    assert!(!accepts_shared(&with_keyword));
}

// ---- エラーコードの一覧 ----

fn error_codes() -> Value {
    read_json(&published_language_dir().join("error-codes.json"))
}

fn code_names(codes: &Value) -> BTreeSet<String> {
    codes["codes"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

fn incomplete_codes(codes: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, entry) in codes["codes"].as_object().unwrap() {
        for field in ["meaning", "next_action"] {
            let text = entry[field].as_str().unwrap_or("");
            if text.is_empty() {
                problems.push(format!("{name}: {field} が空"));
            }
        }
        let used = entry["use_cases"].as_array().map_or(0, Vec::len);
        if used == 0 {
            problems.push(format!("{name}: use_cases が空"));
        }
    }
    problems
}

#[test]
fn すべての_code_が意味と次にすることと返すユースケースを持つ() {
    assert_eq!(incomplete_codes(&error_codes()), Vec::<String>::new());
}

#[test]
fn event_の_rejected_の_code_は_error_codes_json_の_code_と同じ() {
    let schemas = load();
    let listed: BTreeSet<String> =
        schemas.0["event"]["$defs"]["rejected"]["properties"]["code"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|code| code.as_str().unwrap().to_owned())
            .collect();
    assert_eq!(listed, code_names(&error_codes()));
}

#[test]
fn code_を1つ消すと_event_との不一致が見つかる() {
    let mut codes = error_codes();
    codes["codes"]
        .as_object_mut()
        .unwrap()
        .remove("path_outside");
    let schemas = load();
    let listed = schemas.0["event"]["$defs"]["rejected"]["properties"]["code"]["enum"]
        .as_array()
        .unwrap()
        .len();
    assert_ne!(code_names(&codes).len(), listed);
}

#[test]
fn next_action_を空にすると未完成の_code_が見つかる() {
    let mut codes = error_codes();
    codes["codes"]["path_outside"]["next_action"] = json!("");
    assert_eq!(
        incomplete_codes(&codes),
        vec!["path_outside: next_action が空".to_owned()]
    );
}

// ---- arguments の形 ----

fn accepts_arguments(arguments: &Value) -> bool {
    validator_of(&load(), "arguments").is_valid(arguments)
}

#[test]
fn create_の引数は受け入れる() {
    let arguments =
        json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}"});
    assert!(accepts_arguments(&arguments));
}

#[test]
fn create_に定義の無い引数を足すと拒否する() {
    let arguments = json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}", "limit": 1});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn log_に_semantic_を足すと拒否する() {
    let arguments = json!({"command": "log", "semantic": true});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn x_prompt_の無い_true_の値は欠けになる() {
    let schemas = broken("patch", |patch| {
        patch["items"]["properties"]["value"] = json!(true);
    });
    assert_eq!(
        x_prompt_problems(&schemas),
        vec!["patch: /items/properties/value".to_owned()]
    );
}

#[test]
fn 判定の_response_の_examples_は_自分のスキーマに通る() {
    let schemas = load();
    let validator = validator_of(&schemas, "judgment-response");
    let examples = schemas.0["judgment-response"]["examples"]
        .as_array()
        .unwrap()
        .clone();
    let rejected: Vec<String> = examples
        .iter()
        .filter(|example| !validator.is_valid(example))
        .map(Value::to_string)
        .collect();
    assert!(!examples.is_empty());
    assert_eq!(rejected, Vec::<String>::new());
}
