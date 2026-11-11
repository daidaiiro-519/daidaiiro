//! 判定の依頼と直す依頼の材料。prompt の text を作る側（PromptTexts）へ渡す、受動的なデータ。
//! 値はすべて文字列にしてあり、文面の整形（Markdown への差し込み）は text を作る側が持つ。

use semantic_agent_schema_domain::Pointer;
use serde::Serialize;
use serde_json::Value;

/// rule の例 1 件。`value` は JSON の値を 1 行の文字列にしたもの。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExampleText {
    pub value: String,
    pub related: Vec<RelatedValue>,
}

/// 例のときの related_fields の値 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RelatedValue {
    pub pointer: String,
    pub value: String,
}

/// rule 1 件と、それが当たる位置。依頼の節の単位。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleSection {
    pub id: String,
    pub rule: String,
    pub why: String,
    pub check: String,
    /// rule を持つ欄の意味（x-prompt の meaning）。
    pub meaning: String,
    /// rule が当たる値の位置（JSON Pointer）。
    pub locations: Vec<String>,
    pub related_fields: Vec<String>,
    pub good: Vec<ExampleText>,
    pub bad: Vec<ExampleText>,
}

impl RuleSection {
    /// x-prompt の rules の 1 件（`rule`）と、それを持つサブスキーマの meaning から作る。
    pub(crate) fn from_rule(rule: &Value, meaning: &str) -> Self {
        let text = |key: &str| {
            rule.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            id: text("id"),
            rule: text("rule"),
            why: text("why"),
            check: text("check"),
            meaning: meaning.to_owned(),
            locations: Vec::new(),
            related_fields: rule
                .get("related_fields")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            good: examples(rule.get("good")),
            bad: examples(rule.get("bad")),
        }
    }

    /// 位置を足す。同じ位置は 1 度だけ。
    pub(crate) fn add_location(&mut self, location: &Pointer) {
        let location = location.as_str().to_owned();
        if !self.locations.contains(&location) {
            self.locations.push(location);
        }
    }
}

fn examples(list: Option<&Value>) -> Vec<ExampleText> {
    list.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| ExampleText {
                    value: item.get("value").map(Value::to_string).unwrap_or_default(),
                    related: item
                        .get("related")
                        .and_then(Value::as_object)
                        .map(|map| {
                            map.iter()
                                .map(|(pointer, value)| RelatedValue {
                                    pointer: pointer.clone(),
                                    value: value.to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 判定の依頼の材料。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JudgmentRequest {
    pub path: String,
    /// 判定する文書の内容のハッシュ。response にそのまま写す。
    pub hash: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。コマンド行のとき false。text の言い回しが変わる。
    pub mcp: bool,
    /// 判定する組（rule と位置の組）の件数。
    pub pair_count: usize,
    /// 判定済みで値が変わらず、記録の判定を引き継いでいる組の件数。
    pub carried: usize,
    /// rule ごとの節。最初に現れた順。
    pub rules: Vec<RuleSection>,
    /// response の最小の例（最初の組を使う）。JSON の文字列。
    pub example: String,
}

impl JudgmentRequest {
    /// 最初の組を使った response の最小の例。キーの順は、判定の response を読む順に合わせる。
    pub(crate) fn example_of(hash: &str, rule: &str, location: &str) -> String {
        let quoted = |text: &str| Value::String(text.to_owned()).to_string();
        format!(
            "{{\n  \"hash\": {},\n  \"judgments\": [\n    {{\n      \"rule\": {},\n      \"instanceLocation\": {},\n      \"verdict\": \"verified\",\n      \"reason\": \"rule の check に照らした理由\"\n    }}\n  ]\n}}",
            quoted(hash),
            quoted(rule),
            quoted(location),
        )
    }
}

/// 直す位置 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateStep {
    pub instance_location: String,
    /// その位置を指すサブスキーマの meaning。
    pub meaning: String,
}

/// 直す対象の違反 1 件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViolationText {
    /// 機械的な違反は違反したキーワードの位置、AI の判定の違反は rule の id。
    pub rule: String,
    pub instance_location: String,
    /// `machine` か `ai`。
    pub by: String,
    pub reason: String,
    pub related_fields: Vec<String>,
}

/// 直す依頼の材料。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateRequest {
    pub path: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。コマンド行のとき false。text の言い回しが変わる。
    pub mcp: bool,
    pub steps: Vec<UpdateStep>,
    pub violations: Vec<ViolationText>,
    /// 直すときに守る rule の節。違反が在れば AI の判定の違反の rule だけ、無ければ位置の欄が持つ rule すべて。
    pub rules: Vec<RuleSection>,
    /// JSON Patch の最小の例。JSON の文字列。
    pub example: String,
}

impl UpdateRequest {
    /// 最初の位置を使った JSON Patch の最小の例。
    pub(crate) fn example_of(location: &str) -> String {
        let quoted = Value::String(location.to_owned()).to_string();
        format!(
            "[\n  {{\n    \"op\": \"replace\",\n    \"path\": {quoted},\n    \"value\": \"<直した値>\",\n    \"reason\": \"<直す理由>\"\n  }}\n]"
        )
    }
}
