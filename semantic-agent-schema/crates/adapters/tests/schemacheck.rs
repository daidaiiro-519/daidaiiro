//! schemacheck（スキーマの検査）の試験。入力と期待値は試験の中か fixtures/ に置く。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use semantic_agent_schema_adapters::outbound::published_language;
use semantic_agent_schema_adapters::outbound::schemacheck::SchemaCheck;
use semantic_agent_schema_application::ports::{Schemas, Validator};
use semantic_agent_schema_domain::{Document, ErrorCode, Path as DocumentPath, PromptPair};

const ABSTRACT: &str = "urn:semantic-agent-schema:abstract:v1";
const MEMO_SCHEMA: &str = include_str!("scenarios/fixtures/memo.schema.json");
const ORDER_SCHEMA: &str = include_str!("scenarios/fixtures/order.schema.json");

// ---- 道具 ----

fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/schemacheck")
        .join(name)
}

fn checker(name: &str) -> SchemaCheck {
    SchemaCheck::from_directory(&fixture_dir(name).join("schemas")).unwrap()
}

fn inline(sources: &[(&str, &str)]) -> SchemaCheck {
    SchemaCheck::new(
        sources
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect(),
    )
    .unwrap()
}

fn document(text: &str) -> Document {
    Document::new(
        DocumentPath::new("a.json").unwrap(),
        text.as_bytes().to_vec(),
    )
}

fn fixture_document(name: &str, file: &str) -> Document {
    document(&fs::read_to_string(fixture_dir(name).join(file)).unwrap())
}

/// 組を (スキーマの位置, 値の位置) の並びにして、辞書順に並べる。
fn pairs(check: &SchemaCheck, schema_id: &str, document: &Document) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = check
        .evaluate(schema_id, document)
        .unwrap()
        .iter()
        .map(|pair| {
            (
                pair.schema_location().to_owned(),
                pair.instance_location().to_string(),
            )
        })
        .collect();
    found.sort();
    found
}

/// 違反を (値の位置, キーワードの位置, 文面) の並びにする。
fn violations(
    check: &SchemaCheck,
    schema_id: &str,
    document: &Document,
) -> Vec<(String, String, String)> {
    check
        .check(schema_id, document)
        .unwrap()
        .iter()
        .map(|violation| {
            (
                violation.instance_location().to_string(),
                violation.keyword_location().to_owned(),
                violation.message().to_owned(),
            )
        })
        .collect()
}

/// 違反を (値の位置, キーワードの位置) の並びにする。文面を比べないときに使う。
fn rejected_at(check: &SchemaCheck, schema_id: &str, document: &Document) -> Vec<(String, String)> {
    violations(check, schema_id, document)
        .into_iter()
        .map(|(instance, keyword, _)| (instance, keyword))
        .collect()
}

fn owned(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = rows
        .iter()
        .map(|(left, right)| ((*left).to_owned(), (*right).to_owned()))
        .collect();
    rows.sort();
    rows
}

fn location(instance: &str, keyword: &str) -> Vec<(String, String)> {
    vec![(instance.to_owned(), keyword.to_owned())]
}

fn ids_of(check: &SchemaCheck, schema_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = check
        .referenced_definitions(schema_id)
        .unwrap()
        .iter()
        .map(|definition| definition.id().to_owned())
        .collect();
    ids.sort();
    ids
}

// ---- 具体スキーマの組（実験の a ・ a2 ・ b ・ c と共有の定義） ----

#[test]
fn a_同じ定義を_2_か所から参照すると_使う所ごとに組が出る() {
    let found = pairs(
        &checker("a"),
        "urn:example:review:v1",
        &fixture_document("a", "review.json"),
    );
    let review = "urn:example:review:v1#";
    let expected = owned(&[
        (review, ""),
        (&format!("{review}/properties/author"), "/author"),
        (&format!("{review}/$defs/person"), "/author"),
        (
            &format!("{review}/$defs/person/properties/name"),
            "/author/name",
        ),
        (&format!("{review}/properties/reviewer"), "/reviewer"),
        (&format!("{review}/$defs/person"), "/reviewer"),
        (
            &format!("{review}/$defs/person/properties/name"),
            "/reviewer/name",
        ),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn a_違反は_使う所の位置と定義の側のキーワードの位置で出る() {
    let found = violations(
        &checker("a"),
        "urn:example:review:v1",
        &fixture_document("a", "review-bad.json"),
    );
    let person = "urn:example:review:v1#/$defs/person";
    let expected = vec![
        (
            "/author/name".to_owned(),
            format!("{person}/properties/name/minLength"),
            "minLength: got 0, want 1".to_owned(),
        ),
        (
            "/reviewer".to_owned(),
            format!("{person}/additionalProperties"),
            "Additional properties are not allowed ('extra' was unexpected)".to_owned(),
        ),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a2_定義に_x_prompt_が無ければ_使う所の組だけが出る() {
    let found = pairs(
        &checker("a2"),
        "urn:example:review:v1",
        &fixture_document("a", "review.json"),
    );
    let review = "urn:example:review:v1#";
    let expected = owned(&[
        (review, ""),
        (&format!("{review}/properties/author"), "/author"),
        (&format!("{review}/properties/reviewer"), "/reviewer"),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn b_再帰する定義は_止まり_階層の深さに応じて組が増える() {
    let found = pairs(
        &checker("b"),
        "urn:example:tree:v1",
        &fixture_document("b", "tree.json"),
    );
    let tree = "urn:example:tree:v1#";
    let node = format!("{tree}/$defs/node");
    let children = format!("{node}/properties/children");
    let items = format!("{children}/items");
    let label = format!("{node}/properties/label");
    let expected = owned(&[
        (tree, ""),
        (&format!("{tree}/properties/root"), "/root"),
        (&node, "/root"),
        (&label, "/root/label"),
        (&children, "/root/children"),
        (&items, "/root/children/0"),
        (&node, "/root/children/0"),
        (&label, "/root/children/0/label"),
        (&children, "/root/children/0/children"),
        (&items, "/root/children/0/children/0"),
        (&node, "/root/children/0/children/0"),
        (&label, "/root/children/0/children/0/label"),
        (&items, "/root/children/1"),
        (&node, "/root/children/1"),
        (&label, "/root/children/1/label"),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn b_再帰の深い所の違反が_値の位置つきで出る() {
    let found = rejected_at(
        &checker("b"),
        "urn:example:tree:v1",
        &fixture_document("b", "tree-bad.json"),
    );
    let expected = location(
        "/root/children/0/children/0/label",
        "urn:example:tree:v1#/$defs/node/properties/label/minLength",
    );
    assert_eq!(found, expected);
}

#[test]
fn c_別ファイルの参照先の_x_prompt_も_resource_つきで組になる() {
    let found = pairs(
        &checker("c"),
        "urn:example:customer:v1",
        &fixture_document("c", "customer.json"),
    );
    let expected = owned(&[
        ("urn:example:customer:v1#", ""),
        ("urn:example:customer:v1#/properties/home", "/home"),
        ("urn:example:address:v1#", "/home"),
        ("urn:example:address:v1#/properties/city", "/home/city"),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn c_別ファイルの参照先で起きた違反は_参照先の_resource_で出る() {
    let found = rejected_at(
        &checker("c"),
        "urn:example:customer:v1",
        &fixture_document("c", "customer-bad.json"),
    );
    let expected = location(
        "/home/city",
        "urn:example:address:v1#/properties/city/minLength",
    );
    assert_eq!(found, expected);
}

#[test]
fn 共有の定義_order_json_は_定義の側の_x_prompt_も組になる() {
    let found = pairs(
        &checker("shared"),
        "urn:example:order:v1",
        &fixture_document("shared", "order.json"),
    );
    let expected = owned(&[
        ("urn:example:order:v1#", ""),
        ("urn:example:order:v1#/properties/price", "/price"),
        (
            "urn:example:shared:v1#/$defs/money/properties/amount",
            "/price/amount",
        ),
        (
            "urn:example:shared:v1#/$defs/money/properties/currency",
            "/price/currency",
        ),
    ]);
    assert_eq!(found, expected);
}

#[test]
fn 共有の定義_bad_json_の違反は_定義の側のキーワードの位置で出る() {
    let found = rejected_at(
        &checker("shared"),
        "urn:example:order:v1",
        &fixture_document("shared", "bad.json"),
    );
    let money = "urn:example:shared:v1#/$defs/money/properties";
    let expected = vec![
        (
            "/price/amount".to_owned(),
            format!("{money}/amount/minimum"),
        ),
        (
            "/price/currency".to_owned(),
            format!("{money}/currency/enum"),
        ),
    ];
    assert_eq!(found, expected);
}

// ---- 通らなかった枝の組を数えない ----

const ANY_OF_SCHEMA: &str = r#"{
  "$id": "urn:test:any:v1",
  "x-prompt": {"meaning": "ルート", "when": "書くとき", "rules": []},
  "anyOf": [
    {"type": "string", "x-prompt": {"meaning": "文字列の枝", "when": "書くとき", "rules": []}},
    {"type": "integer", "x-prompt": {"meaning": "整数の枝", "when": "書くとき", "rules": []}}
  ]
}"#;

#[test]
fn anyof_通った枝の組だけが出る() {
    let check = inline(&[("any.json", ANY_OF_SCHEMA)]);
    let found = pairs(&check, "urn:test:any:v1", &document("5"));
    let expected = owned(&[("urn:test:any:v1#", ""), ("urn:test:any:v1#/anyOf/1", "")]);
    assert_eq!(found, expected);
}

#[test]
fn anyof_どの枝も通らない文書は_通らなかった枝の組を返さない() {
    let check = inline(&[("any.json", ANY_OF_SCHEMA)]);
    let found = pairs(&check, "urn:test:any:v1", &document("true"));
    assert_eq!(found, owned(&[]));
}

#[test]
fn 違反のある文書は_違反した枝の下の組を返さない() {
    let found = pairs(
        &checker("a"),
        "urn:example:review:v1",
        &fixture_document("a", "review-bad.json"),
    );
    assert_eq!(found, owned(&[]));
}

// ---- Abstract による検査 ----

fn published(name: &str) -> Document {
    document(published_language::schema_by_name(name).unwrap())
}

#[test]
fn abstract_は_design_system_に違反を出さない() {
    let check = inline(&[]);
    assert_eq!(
        rejected_at(&check, ABSTRACT, &published("design-system")),
        vec![]
    );
}

#[test]
fn abstract_は_design_tokens_に違反を出さない() {
    let check = inline(&[]);
    assert_eq!(
        rejected_at(&check, ABSTRACT, &published("design-tokens")),
        vec![]
    );
}

#[test]
fn abstract_は_customer_の_ref_の形を_その位置で拒否する() {
    let check = inline(&[]);
    let customer = fixture_document("c", "schemas/customer.schema.json");
    let found = rejected_at(&check, ABSTRACT, &customer);
    let expected = location(
        "/properties/home/$ref",
        "urn:semantic-agent-schema:abstract:v1#/$defs/keywords/properties/$ref/pattern",
    );
    assert_eq!(found, expected);
}

// ---- 違反の文面（既存シナリオの期待） ----

#[test]
fn シナリオ_order_注文の下限() {
    let check = inline(&[("order.json", ORDER_SCHEMA)]);
    let target = document(r#"{"$schema": "urn:example:order:v1", "items": [{"price": -1}]}"#);
    let found = rejected_at(&check, "urn:example:order:v1", &target);
    let expected = location(
        "/items/0/price",
        "urn:example:order:v1#/properties/items/items/properties/price/minimum",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_memo_必須の欠け() {
    let check = inline(&[("memo.json", MEMO_SCHEMA)]);
    let target = document(r#"{"$schema": "urn:example:memo:v1"}"#);
    let found = rejected_at(&check, "urn:example:memo:v1", &target);
    assert_eq!(found, location("", "urn:example:memo:v1#/required"));
}

#[test]
fn シナリオ_memo_文字数の下限の文面は_親の値の_description_を続けない() {
    let check = inline(&[("memo.json", MEMO_SCHEMA)]);
    let target = document(r#"{"$schema": "urn:example:memo:v1", "title": ""}"#);
    let found = violations(&check, "urn:example:memo:v1", &target);
    let expected = vec![(
        "/title".to_owned(),
        "urn:example:memo:v1#/properties/title/minLength".to_owned(),
        "minLength: got 0, want 1".to_owned(),
    )];
    assert_eq!(found, expected);
}

const CONTACT_SCHEMA: &str = r#"{
  "$schema": "urn:semantic-agent-schema:abstract:v1", "$id": "urn:example:contact:v1",
  "required": ["$schema"], "type": "object", "additionalProperties": false,
  "x-prompt": {"meaning": "テスト用の項目", "when": "テストを書くとき", "rules": []},
  "properties": {
    "$schema": {"const": "urn:example:contact:v1"},
    "birthday": {"type": "string", "format": "date", "x-prompt": {"meaning": "誕生日", "when": "連絡先を書くとき", "rules": []}},
    "mail": {"type": "string", "format": "email", "x-prompt": {"meaning": "連絡先のメール", "when": "連絡先を書くとき", "rules": []}},
    "field": {"type": "string", "format": "json-pointer", "x-prompt": {"meaning": "参照する位置", "when": "連絡先を書くとき", "rules": []}}
  }
}"#;

fn contact_rejection(body: &str) -> Vec<(String, String)> {
    let check = inline(&[("contact.json", CONTACT_SCHEMA)]);
    let target = document(&format!(
        r#"{{"$schema": "urn:example:contact:v1", {body}}}"#
    ));
    rejected_at(&check, "urn:example:contact:v1", &target)
}

#[test]
fn シナリオ_contact_date_の_format() {
    let found = contact_rejection(r#""birthday": "2026-13-01""#);
    let expected = location(
        "/birthday",
        "urn:example:contact:v1#/properties/birthday/format",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_contact_email_の_format() {
    let found = contact_rejection(r#""mail": "not-a-mail""#);
    let expected = location("/mail", "urn:example:contact:v1#/properties/mail/format");
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_contact_json_pointer_の_format() {
    let found = contact_rejection(r#""field": "items/0""#);
    let expected = location("/field", "urn:example:contact:v1#/properties/field/format");
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_contact_正しい値は通る() {
    let found = contact_rejection(
        r#""birthday": "2026-01-31", "mail": "a@example.com", "field": "/items/0""#,
    );
    assert_eq!(found, vec![]);
}

const NAME_X_VIEW_CONCRETE: &str = r#"{
  "$schema": "urn:semantic-agent-schema:abstract:v1", "$id": "urn:example:a:v1",
  "required": ["$schema"], "type": "object", "additionalProperties": false,
  "x-prompt": {"meaning": "テスト用の項目", "when": "テストを書くとき", "rules": []},
  "properties": {
    "$schema": {"const": "urn:example:a:v1"},
    "name": {"type": "string", "x-view": "name", "x-prompt": {"meaning": "名前", "when": "名前を書くとき", "rules": []}}
  }
}"#;

#[test]
fn シナリオ_x_view_をルートでない所に書いた_concrete() {
    let found = rejected_at(&inline(&[]), ABSTRACT, &document(NAME_X_VIEW_CONCRETE));
    let expected = location(
        "/properties/name/x-view",
        "urn:semantic-agent-schema:dialect:v1#/properties/x-view",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_format_に_機械で確かめられない名前を書いた_concrete() {
    let concrete = r#"{"$schema": "urn:semantic-agent-schema:abstract:v1", "$id": "urn:example:fmt:v1", "required": ["$schema"], "type": "object", "additionalProperties": false, "x-prompt": {"meaning": "テスト用の項目", "when": "テストを書くとき", "rules": []}, "properties": {"$schema": {"const": "urn:example:fmt:v1"}, "phone": {"type": "string", "format": "phone", "x-prompt": {"meaning": "電話番号", "when": "書くとき", "rules": []}}}}"#;
    let found = rejected_at(&inline(&[]), ABSTRACT, &document(concrete));
    let expected = location(
        "/properties/phone/format",
        "urn:semantic-agent-schema:abstract:v1#/$defs/keywords/properties/format/enum",
    );
    assert_eq!(found, expected);
}

const TAGS_WITHOUT_ADDITIONAL: &str = r#"{
  "$schema": "urn:semantic-agent-schema:abstract:v1", "$id": "urn:example:a:v1",
  "required": ["$schema", "tags"], "type": "object", "additionalProperties": false,
  "x-prompt": {"meaning": "テスト用の項目", "when": "テスト用の項目を書くとき", "rules": []},
  "properties": {
    "$schema": {"const": "urn:example:a:v1"},
    "tags": {"type": "array", "x-prompt": {"meaning": "タグ", "when": "タグを書くとき", "rules": []},
      "items": {"type": "object", "x-prompt": {"meaning": "タグ1件", "when": "タグ1件を書くとき", "rules": []},
        "properties": {"name": {"type": "string", "minLength": 1, "description": "タグの名前。空にしない",
          "x-prompt": {"meaning": "名前", "when": "名前を書くとき", "rules": []}}}}}
  }
}"#;

#[test]
fn シナリオ_additional_properties_の無い_object_は_3_件の違反() {
    let found = violations(&inline(&[]), ABSTRACT, &document(TAGS_WITHOUT_ADDITIONAL));
    assert_eq!(found.len(), 3);
}

#[test]
fn シナリオ_additional_properties_の無い_object_の_2_件目の文面() {
    let found = violations(&inline(&[]), ABSTRACT, &document(TAGS_WITHOUT_ADDITIONAL));
    let expected = (
        "/properties/tags/items".to_owned(),
        "urn:semantic-agent-schema:abstract:v1#/$defs/shape/allOf/0/then/anyOf/0/required"
            .to_owned(),
        "missing property 'additionalProperties'（type が object なら additionalProperties か unevaluatedProperties（false かサブスキーマ）を書く。書かないと、x-prompt の無い値を AI が書けてしまう）".to_owned(),
    );
    assert_eq!(found[1], expected);
}

#[test]
fn シナリオ_タグの名前が空のインスタンスの文面() {
    let check = inline(&[(
        "a.json",
        &TAGS_WITHOUT_ADDITIONAL.replace(
            r#""x-prompt": {"meaning": "タグ1件", "when": "タグ1件を書くとき", "rules": []},"#,
            r#""x-prompt": {"meaning": "タグ1件", "when": "タグ1件を書くとき", "rules": []}, "additionalProperties": false,"#,
        ),
    )]);
    let target = document(r#"{"$schema": "urn:example:a:v1", "tags": [{"name": ""}]}"#);
    let found = violations(&check, "urn:example:a:v1", &target);
    let expected = vec![(
        "/tags/0/name".to_owned(),
        "urn:example:a:v1#/properties/tags/items/properties/name/minLength".to_owned(),
        "minLength: got 0, want 1（タグの名前。空にしない）".to_owned(),
    )];
    assert_eq!(found, expected);
}

const JUDGMENT_RESPONSE: &str = "urn:semantic-agent-schema:judgment-response:v1";
const HASH: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

fn judgment_with_verdict(verdict: &str) -> Document {
    document(&format!(
        r#"{{"hash": "{HASH}", "judgments": [{{"rule": "title-short", "instanceLocation": "/title", "verdict": "{verdict}", "reason": "r"}}]}}"#
    ))
}

const VERDICT_ENUM: &str = "urn:semantic-agent-schema:judgment-response:v1#/properties/judgments/items/properties/verdict/enum";

#[test]
fn シナリオ_judgments_知らない_verdict() {
    let found = rejected_at(
        &inline(&[]),
        JUDGMENT_RESPONSE,
        &judgment_with_verdict("ok"),
    );
    assert_eq!(found, location("/judgments/0/verdict", VERDICT_ENUM));
}

#[test]
fn シナリオ_judgments_not_judged_は渡せない() {
    let found = rejected_at(
        &inline(&[]),
        JUDGMENT_RESPONSE,
        &judgment_with_verdict("not-judged"),
    );
    assert_eq!(found, location("/judgments/0/verdict", VERDICT_ENUM));
}

#[test]
fn シナリオ_judgments_hash_が無い() {
    let found = rejected_at(
        &inline(&[]),
        JUDGMENT_RESPONSE,
        &document(r#"{"judgments": []}"#),
    );
    let expected = location(
        "",
        "urn:semantic-agent-schema:judgment-response:v1#/required",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_patch_の_value_が無い() {
    let target = document(r#"[{"op": "replace", "path": "/title", "reason": "直す"}]"#);
    let found = rejected_at(&inline(&[]), "urn:semantic-agent-schema:patch:v1", &target);
    let expected = location(
        "/0",
        "urn:semantic-agent-schema:patch:v1#/items/allOf/0/then/required",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_patch_の_reason_が無い() {
    let target = document(r#"[{"op": "replace", "path": "/title", "value": "週次"}]"#);
    let found = rejected_at(&inline(&[]), "urn:semantic-agent-schema:patch:v1", &target);
    let expected = location(
        "/0",
        "urn:semantic-agent-schema:patch:v1#/items/allOf/2/then/required",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_patch_の_reason_が空() {
    let target =
        document(r#"[{"op": "replace", "path": "/title", "value": "週次", "reason": ""}]"#);
    let found = rejected_at(&inline(&[]), "urn:semantic-agent-schema:patch:v1", &target);
    let expected = location(
        "/0/reason",
        "urn:semantic-agent-schema:patch:v1#/items/properties/reason/minLength",
    );
    assert_eq!(found, expected);
}

#[test]
fn シナリオ_patch_の_test_は_reason_が無くても通る() {
    let target = document(r#"[{"op": "test", "path": "/title", "value": "週次"}]"#);
    let violations = SchemaCheck::new(Vec::new())
        .unwrap()
        .check("urn:semantic-agent-schema:patch:v1", &target)
        .unwrap();
    assert_eq!(violations, Vec::new());
}

#[test]
fn シナリオ_design_system_の必須の欠けが_最初の違反() {
    let target = document(
        r#"{"$schema": "urn:semantic-agent-schema:design-system:v1", "templateLanguage": {"name": "minijinja", "version": "2"}, "tokens": "system.tokens.json"}"#,
    );
    let found = rejected_at(
        &inline(&[]),
        "urn:semantic-agent-schema:design-system:v1",
        &target,
    );
    let expected = location("", "urn:semantic-agent-schema:design-system:v1#/required");
    assert_eq!(found, expected);
}

// ---- 参照の集まり ----

fn chain_schemas() -> SchemaCheck {
    inline(&[
        (
            "a.json",
            r#"{"$id": "urn:t:a", "properties": {"x": {"$ref": "urn:t:b#/$defs/x"}}}"#,
        ),
        (
            "b.json",
            r#"{"$id": "urn:t:b", "$defs": {"x": {"$ref": "urn:t:c"}}}"#,
        ),
        ("c.json", r#"{"$id": "urn:t:c", "type": "string"}"#),
    ])
}

#[test]
fn 参照の集まりは_推移的に取れる() {
    let found = ids_of(&chain_schemas(), "urn:t:a");
    assert_eq!(found, vec!["urn:t:b".to_owned(), "urn:t:c".to_owned()]);
}

#[test]
fn 参照の集まりは_スキーマの内容も返す() {
    let definitions = chain_schemas().referenced_definitions("urn:t:b").unwrap();
    let contents: Vec<String> = definitions
        .iter()
        .map(|definition| definition.content().to_owned())
        .collect();
    assert_eq!(
        contents,
        vec![r#"{"$id":"urn:t:c","type":"string"}"#.to_owned()]
    );
}

#[test]
fn 参照が無いスキーマの集まりは空() {
    assert_eq!(ids_of(&chain_schemas(), "urn:t:c"), Vec::<String>::new());
}

fn cycle_schemas() -> SchemaCheck {
    inline(&[
        (
            "a.json",
            r#"{"$id": "urn:t:a", "properties": {"x": {"$ref": "urn:t:b"}}}"#,
        ),
        (
            "b.json",
            r#"{"$id": "urn:t:b", "properties": {"y": {"$ref": "urn:t:a"}}}"#,
        ),
    ])
}

#[test]
fn 輪になった参照の集まりは_止まり_自分自身を含めない() {
    assert_eq!(
        ids_of(&cycle_schemas(), "urn:t:a"),
        vec!["urn:t:b".to_owned()]
    );
}

#[test]
fn 値を進める再帰の輪は_拒否しない() {
    let found = rejected_at(
        &cycle_schemas(),
        "urn:t:a",
        &document(r#"{"x": {"y": {}}}"#),
    );
    assert_eq!(found, vec![]);
}

fn reject_code(sources: &[(&str, &str)], schema_id: &str) -> ErrorCode {
    inline(sources)
        .check(schema_id, &document("1"))
        .unwrap_err()
        .code()
}

#[test]
fn 値を進めない参照の輪は_別ファイルをまたいでも拒否される() {
    let code = reject_code(
        &[
            ("a.json", r#"{"$id": "urn:t:a", "$ref": "urn:t:b"}"#),
            ("b.json", r#"{"$id": "urn:t:b", "$ref": "urn:t:a"}"#),
        ],
        "urn:t:a",
    );
    assert_eq!(code, ErrorCode::SchemaViolation);
}

#[test]
fn 値を進めない参照の輪は_同じファイルの定義どうしでも拒否される() {
    let code = reject_code(
        &[(
            "a.json",
            r##"{"$id": "urn:t:a", "$ref": "#/$defs/x", "$defs": {"x": {"$ref": "#/$defs/y"}, "y": {"$ref": "#/$defs/x"}}}"##,
        )],
        "urn:t:a",
    );
    assert_eq!(code, ErrorCode::SchemaViolation);
}

#[test]
fn allof_を通る自分自身への参照も_拒否される() {
    let code = reject_code(
        &[(
            "a.json",
            r##"{"$id": "urn:t:a", "allOf": [{"$ref": "#"}]}"##,
        )],
        "urn:t:a",
    );
    assert_eq!(code, ErrorCode::SchemaViolation);
}

#[test]
fn 輪の参照は_評価でも拒否される() {
    let check = inline(&[("a.json", r##"{"$id": "urn:t:a", "$ref": "#"}"##)]);
    let code = check
        .evaluate("urn:t:a", &document("1"))
        .unwrap_err()
        .code();
    assert_eq!(code, ErrorCode::SchemaViolation);
}

// ---- 失敗 ----

#[test]
fn 登録のないスキーマを指すと_schema_not_found() {
    let code = reject_code(&[], "urn:t:none");
    assert_eq!(code, ErrorCode::SchemaNotFound);
}

#[test]
fn 同じ_id_のスキーマが_2_つあると_schema_duplicate() {
    let sources = vec![
        ("a.json".to_owned(), r#"{"$id": "urn:t:a"}"#.to_owned()),
        ("b.json".to_owned(), r#"{"$id": "urn:t:a"}"#.to_owned()),
    ];
    assert_eq!(
        SchemaCheck::new(sources)
            .err()
            .map(|failure| failure.code()),
        Some(ErrorCode::SchemaDuplicate)
    );
}

#[test]
fn 埋め込みのスキーマと同じ_id_も_schema_duplicate() {
    let sources = vec![("a.json".to_owned(), format!(r#"{{"$id": "{ABSTRACT}"}}"#))];
    assert_eq!(
        SchemaCheck::new(sources)
            .err()
            .map(|failure| failure.code()),
        Some(ErrorCode::SchemaDuplicate)
    );
}

#[test]
fn 解けない_ref_を持つスキーマは_登録の時点で_schema_violation() {
    let sources = vec![(
        "a.json".to_owned(),
        r#"{"$id": "urn:t:a", "properties": {"x": {"$ref": "urn:t:nothing"}}}"#.to_owned(),
    )];
    assert_eq!(
        SchemaCheck::new(sources)
            .err()
            .map(|failure| failure.code()),
        Some(ErrorCode::SchemaViolation)
    );
}

#[test]
fn json_として読めない文書は_invalid_json() {
    let check = inline(&[("a.json", r#"{"$id": "urn:t:a"}"#)]);
    let code = check.check("urn:t:a", &document("{")).unwrap_err().code();
    assert_eq!(code, ErrorCode::InvalidJson);
}

// ---- 規模 ----

fn scale_document(count: usize) -> Document {
    let items: Vec<String> = (0..count)
        .map(|index| format!(r#"{{"id": {index}, "label": "項目{index}", "note": "n"}}"#))
        .collect();
    document(&format!(
        r#"{{"$schema": "urn:example:scale:v1", "items": [{}]}}"#,
        items.join(", ")
    ))
}

#[test]
fn 規模の文書でも_組は_項目ごとに_4_つと_固定の_2_つ() {
    let started = Instant::now();
    let found = checker("scale")
        .evaluate("urn:example:scale:v1", &scale_document(1000))
        .unwrap();
    eprintln!("1000 件の evaluate: {:?}", started.elapsed());
    assert_eq!(found.len(), 2 + 4 * 1000);
}

#[test]
fn 組のスキーマの位置は_同じ位置の組で_1_つの文字列を共有する() {
    let found = checker("scale")
        .evaluate("urn:example:scale:v1", &scale_document(100))
        .unwrap();
    let texts: HashSet<&str> = found.iter().map(PromptPair::schema_location).collect();
    let allocations: HashSet<*const u8> = found
        .iter()
        .map(|pair| pair.schema_location().as_ptr())
        .collect();
    assert_eq!(allocations.len(), texts.len());
}
