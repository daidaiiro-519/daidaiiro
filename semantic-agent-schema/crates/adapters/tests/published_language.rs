//! 公開された言葉（ワークスペースの根の published-language/）のスキーマを検査する試験。
//! 検査の関数は、問題の一覧を返す。空なら通る。壊した写しに当てて、問題が出ることも確かめる。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::{Registry, Resource, uri};
use semantic_agent_schema_domain::ids;
use serde_json::{Value, json};

const ABSTRACT: &str = "urn:semantic-agent-schema:abstract:v2";
const SHARED_DEFINITIONS: &str = "urn:semantic-agent-schema:shared-definitions:v2";

/// x-prompt を課す、データのスキーマ。
const WITH_X_PROMPT: [&str; 7] = [
    "arguments",
    "design-system",
    "design-tokens",
    "error-code",
    "event",
    "judgment-response",
    "patch",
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

fn id_problems(schemas: &Schemas) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, schema) in &schemas.0 {
        let actual = id_of(schema);
        let pattern = format!("urn:semantic-agent-schema:{name}:v2");
        if actual != pattern {
            problems.push(format!("{name}: $id {actual} / 形 {pattern}"));
        }
    }
    let unique: BTreeSet<&str> = schemas.0.values().map(id_of).collect();
    if unique.len() != schemas.0.len() {
        problems.push("$id が重なっている".to_owned());
    }
    problems
}

/// domain の ids の定数（名前と `$id`）と、スキーマのファイルの `$id` の差。
fn constant_problems(schemas: &Schemas, constants: &[(&str, &str)]) -> Vec<String> {
    let listed: BTreeSet<String> = constants
        .iter()
        .map(|(name, id)| format!("{name} = {id}"))
        .collect();
    let files: BTreeSet<String> = schemas
        .0
        .iter()
        .map(|(name, schema)| format!("{name} = {}", id_of(schema)))
        .collect();
    listed
        .difference(&files)
        .map(|item| format!("定数のみ: {item}"))
        .chain(
            files
                .difference(&listed)
                .map(|item| format!("ファイルのみ: {item}")),
        )
        .collect()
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
    json!({"meaning": meaning, "rules": []})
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
fn 全スキーマの_id_が名前の形に一致し重ならない() {
    assert_eq!(id_problems(&load()), Vec::<String>::new());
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
fn domain_の_ids_の定数は_スキーマのファイルの_id_と一致する() {
    assert_eq!(
        constant_problems(&load(), &ids::SCHEMA_NAMES_AND_IDS),
        Vec::<String>::new()
    );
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
        patch["$id"] = json!("urn:semantic-agent-schema:patch:v3");
    });
    let problems = id_problems(&schemas);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn id_を重ねると重なりが見つかる() {
    let schemas = broken("patch", |patch| {
        patch["$id"] = json!("urn:semantic-agent-schema:event:v2");
    });
    assert!(id_problems(&schemas).contains(&"$id が重なっている".to_owned()));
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

// ---- x-prompt の項目定義（語彙） ----

/// 題名の欄に rule を 1 件持たせた Concrete。rule は `rule` のキーで上書きして作る。
fn concrete_with_rule(overrides: Value) -> Value {
    let mut rule = json!({
        "id": "title-what",
        "rule": "題名に、何をするか（対象と行為）を入れる",
        "why": "題名だけを見た人が、開かずに選べるように",
        "related_fields": [],
        "bad": [{"value": "計画"}],
        "good": [{"value": "春の新商品の販促を始める計画"}]
    });
    for (key, value) in overrides.as_object().unwrap() {
        rule[key] = value.clone();
    }
    concrete(json!({
        "properties": {
            "$schema": {"const": "urn:example:note:v1"},
            "title": {"type": "string", "x-prompt": {"meaning": "題名", "rules": [rule]}}
        }
    }))
}

#[test]
fn 項目定義どおりの_rule_は受け入れる() {
    assert!(accepts_concrete(&concrete_with_rule(json!({}))));
}

#[test]
fn 位置の書き方の表() {
    let cases = [
        ("ルートからの位置", "/start", true),
        ("相対 JSON Pointer", "1/start", true),
        ("自分の下を指す相対", "0/x", true),
        ("上がる段数だけ", "1", true),
        ("末尾が # の相対", "1#", false),
        ("段数が先頭 0 の相対", "01/start", false),
        ("添字の足し引き", "1+1/start", false),
        ("先頭が / でも数字でもない", "start", false),
    ];
    let wrong: Vec<&str> = cases
        .iter()
        .filter(|(_, location, accepted)| {
            let related = json!({"related_fields": [location]});
            accepts_concrete(&concrete_with_rule(related)) != *accepted
        })
        .map(|(name, ..)| *name)
        .collect();
    assert_eq!(wrong, Vec::<&str>::new());
}

#[test]
fn 例の_related_のキーにも相対_json_pointer_を書ける() {
    let with_key = concrete_with_rule(json!({
        "related_fields": ["1/start"],
        "good": [{"value": "x", "related": {"1/start": "2026-01-01"}}]
    }));
    let bad_key = concrete_with_rule(json!({
        "related_fields": ["1/start"],
        "good": [{"value": "x", "related": {"1#": "2026-01-01"}}]
    }));
    assert!(accepts_concrete(&with_key));
    assert!(!accepts_concrete(&bad_key));
}

#[test]
fn good_か_bad_が空の_rule_は拒否する() {
    assert!(!accepts_concrete(&concrete_with_rule(json!({"good": []}))));
    assert!(!accepts_concrete(&concrete_with_rule(json!({"bad": []}))));
}

#[test]
fn check_を持つ_rule_は拒否する() {
    assert!(!accepts_concrete(&concrete_with_rule(
        json!({"check": "題名に対象と行為が入っているか"})
    )));
}

#[test]
fn when_を持つ_x_prompt_は拒否する() {
    let with_when = concrete(json!({
        "x-prompt": {"meaning": "メモ", "when": "メモを書くとき", "rules": []}
    }));
    assert!(!accepts_concrete(&with_when));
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

// ---- エラーコード ----

/// 内部データ（adapters の data/error-messages.json）。
fn error_messages() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/error-messages.json");
    read_json(&path)
}

fn message_code_names(messages: &Value) -> BTreeSet<String> {
    messages["codes"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

/// error-code スキーマの列挙（oneOf の const）の値。
fn enum_code_names(schemas: &Schemas) -> BTreeSet<String> {
    schemas.0["error-code"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["const"].as_str().unwrap().to_owned())
        .collect()
}

/// 意味を持たない列挙の値。
fn meaningless_codes(schemas: &Schemas) -> Vec<String> {
    schemas.0["error-code"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["description"].as_str().unwrap_or("").is_empty())
        .map(|entry| format!("{}: description が空", entry["const"]))
        .collect()
}

/// 列挙と内部データの code の集合の差。
fn code_set_problems(schemas: &Schemas, messages: &Value) -> Vec<String> {
    let listed = enum_code_names(schemas);
    let held = message_code_names(messages);
    listed
        .difference(&held)
        .map(|code| format!("列挙のみ: {code}"))
        .chain(
            held.difference(&listed)
                .map(|code| format!("内部データのみ: {code}")),
        )
        .collect()
}

fn incomplete_codes(messages: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, entry) in messages["codes"].as_object().unwrap() {
        let text = entry["next_action"].as_str().unwrap_or("");
        if text.is_empty() {
            problems.push(format!("{name}: next_action が空"));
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
    assert_eq!(
        meaningless_codes(&load())
            .into_iter()
            .chain(incomplete_codes(&error_messages()))
            .collect::<Vec<_>>(),
        Vec::<String>::new()
    );
}

#[test]
fn 内部データの_code_は_error_code_スキーマの列挙と同じ() {
    assert_eq!(
        code_set_problems(&load(), &error_messages()),
        Vec::<String>::new()
    );
}

#[test]
fn 列挙から_code_を1つ消すと内部データとの不一致が見つかる() {
    let schemas = broken("error-code", |schema| {
        schema["oneOf"]
            .as_array_mut()
            .unwrap()
            .retain(|entry| entry["const"] != "path_outside");
    });
    assert_eq!(
        code_set_problems(&schemas, &error_messages()),
        vec!["内部データのみ: path_outside".to_owned()]
    );
}

#[test]
fn next_action_を空にすると未完成の_code_が見つかる() {
    let mut messages = error_messages();
    messages["codes"]["path_outside"]["next_action"] = json!("");
    assert_eq!(
        incomplete_codes(&messages),
        vec!["path_outside: next_action が空".to_owned()]
    );
}

// ---- arguments の形 ----

fn accepts_arguments(arguments: &Value) -> bool {
    validator_of(&load(), "arguments").is_valid(arguments)
}

#[test]
fn create_の引数は受け入れる() {
    let arguments = json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}", "reason": "メモを作る"});
    assert!(accepts_arguments(&arguments));
}

#[test]
fn create_に_reason_が無ければ拒否する() {
    let arguments =
        json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}"});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn create_の_reason_が空なら拒否する() {
    let arguments = json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}", "reason": ""});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn create_に定義の無い引数を足すと拒否する() {
    let arguments = json!({"command": "create", "paths": ["a.json"], "schemas": ["s"], "json": "{}", "reason": "r", "limit": 1});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn validate_に_semantic_を足すと拒否する() {
    let arguments =
        json!({"command": "validate", "paths": ["a.json"], "schemas": ["s"], "semantic": true});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn validate_に_judgments_を足すと拒否する() {
    let arguments =
        json!({"command": "validate", "paths": ["a.json"], "schemas": ["s"], "judgments": "{}"});
    assert!(!accepts_arguments(&arguments));
}

#[test]
fn コマンドは_9_つだけで_外したコマンドは拒否する() {
    let schemas = load();
    let commands: Vec<&str> = schemas.0["arguments"]["properties"]["command"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    let removed = ["search", "log", "semantic"];
    let accepted: Vec<&str> = removed
        .iter()
        .copied()
        .filter(|name| accepts_arguments(&json!({"command": name, "paths": ["a.json"]})))
        .collect();
    assert_eq!(
        (commands, accepted),
        (
            vec![
                "describe", "create", "update", "validate", "judge", "render", "history",
                "improve", "review"
            ],
            Vec::<&str>::new()
        )
    );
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
