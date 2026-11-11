//! 依頼の材料。判定の依頼 ・ 直す依頼 ・ 生成の依頼の text を作る側（PromptTexts）へ渡す、受動的なデータ。
//! 値はすべて文字列にしてあり、文面の整形（Markdown への差し込み）は text を作る側が持つ。
//! 材料を作る決まり（目的 ・ 位置ごとのいまの値 ・ 変更の理由を何に添えるか）は、ドメインサービス「依頼の材料を作る」が持つ。

use serde_json::{Value, json};

/// rule の例 1 件。`value` は JSON の値を 1 行の文字列にしたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExampleText {
    pub value: String,
    pub related: Vec<RelatedValue>,
}

/// 関連する欄の値 1 件。`pointer` は、例のときは rule に書かれた位置、位置ごとのときはルートからの位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedValue {
    pub pointer: String,
    pub value: String,
}

impl RelatedValue {
    fn to_json(&self) -> Value {
        json!({"pointer": self.pointer, "value": self.value})
    }
}

impl ExampleText {
    fn to_json(&self) -> Value {
        json!({
            "value": self.value,
            "related": self.related.iter().map(RelatedValue::to_json).collect::<Vec<_>>(),
        })
    }
}

/// rule が当たる位置 1 件と、その位置に添える材料。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetText {
    /// 値の位置（JSON Pointer）。
    pub location: String,
    /// その位置のいまの値（JSON を 1 行にした文字列）。文書全体を見ないと決められない位置は `None`。
    pub value: Option<String>,
    /// 文書全体を見ないと決められない位置（ルート）なら true。値を添えず、ファイルを開いて読むよう書く。
    pub whole_document: bool,
    /// rule の関連する欄のいまの値。ルートからの位置に解決して並べる。
    pub related: Vec<RelatedValue>,
    /// その位置の最後の change の理由。記録が無ければ `None`。
    pub change_reason: Option<String>,
}

impl TargetText {
    /// 位置だけを持つ。値 ・ 関連する欄 ・ 変更の理由は、材料を作るときに添える。
    pub fn at(location: &str) -> Self {
        Self {
            location: location.to_owned(),
            value: None,
            whole_document: false,
            related: Vec::new(),
            change_reason: None,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "location": self.location,
            "value": self.value,
            "whole_document": self.whole_document,
            "related": self.related.iter().map(RelatedValue::to_json).collect::<Vec<_>>(),
            "change_reason": self.change_reason,
        })
    }
}

/// rule 1 件と、それが当たる位置。依頼の節の単位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSection {
    pub id: String,
    pub rule: String,
    pub why: String,
    /// rule を持つ欄の意味（x-prompt の meaning）。
    pub meaning: String,
    /// rule が当たる位置と、位置ごとの材料。
    pub targets: Vec<TargetText>,
    pub related_fields: Vec<String>,
    pub good: Vec<ExampleText>,
    pub bad: Vec<ExampleText>,
}

impl RuleSection {
    /// x-prompt の rules の 1 件（`rule`）と、それを持つサブスキーマの meaning から作る。位置は持たない。
    pub fn from_rule(rule: &Value, meaning: &str) -> Self {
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
            meaning: meaning.to_owned(),
            targets: Vec::new(),
            related_fields: related_fields_of(rule),
            good: examples(rule.get("good")),
            bad: examples(rule.get("bad")),
        }
    }

    /// 位置を足す。同じ位置は 1 度だけ。足したら true。
    pub fn add_target(&mut self, target: TargetText) -> bool {
        if self
            .targets
            .iter()
            .any(|known| known.location == target.location)
        {
            return false;
        }
        self.targets.push(target);
        true
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "rule": self.rule,
            "why": self.why,
            "meaning": self.meaning,
            "targets": self.targets.iter().map(TargetText::to_json).collect::<Vec<_>>(),
            "related_fields": self.related_fields,
            "good": self.good.iter().map(ExampleText::to_json).collect::<Vec<_>>(),
            "bad": self.bad.iter().map(ExampleText::to_json).collect::<Vec<_>>(),
        })
    }
}

/// x-prompt の rule の `related_fields`（書かれたままの文字列）。
pub(crate) fn related_fields_of(rule: &Value) -> Vec<String> {
    rule.get("related_fields")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgmentRequest {
    pub path: String,
    /// 判定する文書の内容のハッシュ。response にそのまま写す。
    pub content_hash: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。コマンド行のとき false。text の言い回しが変わる。
    pub mcp: bool,
    /// 文書の目的（ルートの x-prompt の meaning）。
    pub purpose: String,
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
    pub fn example_of(content_hash: &str, rule: &str, location: &str) -> String {
        let quoted = |text: &str| Value::String(text.to_owned()).to_string();
        format!(
            "{{\n  \"contentHash\": {},\n  \"judgments\": [\n    {{\n      \"rule\": {},\n      \"instanceLocation\": {},\n      \"verdict\": \"verified\",\n      \"reason\": \"<値を引用し、rule を満たすかに「はい ・ いいえ」で答え、根拠を書く>\"\n    }}\n  ]\n}}",
            quoted(content_hash),
            quoted(rule),
            quoted(location),
        )
    }

    /// テンプレートへ渡す値。
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "content_hash": self.content_hash,
            "next": self.next,
            "mcp": self.mcp,
            "purpose": self.purpose,
            "pair_count": self.pair_count,
            "carried": self.carried,
            "rules": self.rules.iter().map(RuleSection::to_json).collect::<Vec<_>>(),
            "example": self.example,
        })
    }
}

/// 直す位置 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateStep {
    pub instance_location: String,
    /// その位置を指すサブスキーマの meaning。
    pub meaning: String,
}

/// 直す対象の違反 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRequest {
    pub path: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。コマンド行のとき false。text の言い回しが変わる。
    pub mcp: bool,
    /// 文書の目的（ルートの x-prompt の meaning）。
    pub purpose: String,
    pub steps: Vec<UpdateStep>,
    pub violations: Vec<ViolationText>,
    /// 直すときに守る rule の節。違反が在れば AI の判定の違反の rule だけ、無ければ位置の欄が持つ rule すべて。
    pub rules: Vec<RuleSection>,
    /// JSON Patch の最小の例。JSON の文字列。
    pub example: String,
}

impl UpdateRequest {
    /// 最初の位置を使った JSON Patch の最小の例。
    pub fn example_of(location: &str) -> String {
        let quoted = Value::String(location.to_owned()).to_string();
        format!(
            "[\n  {{\n    \"op\": \"replace\",\n    \"path\": {quoted},\n    \"value\": \"<直した値>\",\n    \"reason\": \"<直す理由>\"\n  }}\n]"
        )
    }

    /// テンプレートへ渡す値。
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "next": self.next,
            "mcp": self.mcp,
            "purpose": self.purpose,
            "steps": self.steps.iter().map(|step| json!({
                "instance_location": step.instance_location,
                "meaning": step.meaning,
            })).collect::<Vec<_>>(),
            "violations": self.violations.iter().map(|violation| json!({
                "rule": violation.rule,
                "instance_location": violation.instance_location,
                "by": violation.by,
                "reason": violation.reason,
                "related_fields": violation.related_fields,
            })).collect::<Vec<_>>(),
            "rules": self.rules.iter().map(RuleSection::to_json).collect::<Vec<_>>(),
            "example": self.example,
        })
    }
}

/// 生成の依頼の位置 1 件。x-prompt を持つサブスキーマ。x-prompt は、ここに 1 回だけ入れる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationStep {
    /// サブスキーマの位置（`#` から始まる JSON Pointer）。
    pub keyword_location: String,
    pub title: Option<String>,
    pub description: Option<String>,
    /// x-prompt の meaning。
    pub meaning: String,
    /// x-prompt の rules。位置は持たない。
    pub rules: Vec<RuleSection>,
}

/// 生成の依頼の材料。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationRequest {
    pub path: String,
    /// 作る文書が従う Concrete の `$id`。
    pub schema_id: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。コマンド行のとき false。text の言い回しが変わる。
    pub mcp: bool,
    /// 文書の目的（ルートの x-prompt の meaning）。
    pub purpose: String,
    pub steps: Vec<GenerationStep>,
    /// 作る文書の形（x-prompt を除いた JSON Schema。参照先の定義を `$defs` に取り込む）。JSON の文字列。
    pub shape: String,
}

impl GenerationRequest {
    /// テンプレートへ渡す値。
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "schema_id": self.schema_id,
            "next": self.next,
            "mcp": self.mcp,
            "purpose": self.purpose,
            "steps": self.steps.iter().map(|step| json!({
                "keyword_location": step.keyword_location,
                "title": step.title,
                "description": step.description,
                "meaning": step.meaning,
                "rules": step.rules.iter().map(RuleSection::to_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "shape": self.shape,
        })
    }
}

/// 改善の依頼に並べる、判定 1 件。Concrete の violated と、従う文書の unverified に使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImprovementFinding {
    /// 判定した文書の path。Concrete の判定なら、Concrete の path。
    pub document: String,
    /// 判定した値の位置。
    pub instance_location: String,
    /// 判定した rule の id。
    pub rule: String,
    /// 文書のいまの値（JSON を 1 行にした文字列）。Concrete の判定には無い。
    pub value: Option<String>,
    /// 判定の理由。
    pub reason: String,
}

impl ImprovementFinding {
    fn to_json(&self) -> Value {
        json!({
            "document": self.document,
            "instance_location": self.instance_location,
            "rule": self.rule,
            "value": self.value,
            "reason": self.reason,
        })
    }
}

/// 改善の依頼の、x-prompt の位置 1 件。いまの rule と、集めた判定を持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImprovementPosition {
    /// Concrete の側の位置（`#` から始まる JSON Pointer）。
    pub keyword_location: String,
    /// x-prompt の meaning。
    pub meaning: String,
    /// いまの rule ・ good ・ bad。
    pub rules: Vec<RuleSection>,
    /// Concrete を Abstract で判定した violated。
    pub concrete_violated: Vec<ImprovementFinding>,
    /// 従う文書の unverified。
    pub unverified: Vec<ImprovementFinding>,
}

/// 集めなかった文書 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedText {
    pub path: String,
    /// 集めなかった理由（文書がいまは無い ・ 判定した位置が文書に無い ・ 別の Concrete に従う）。
    pub why: String,
}

/// 改善の依頼の材料。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImprovementRequest {
    /// 改善する Concrete の `$id`。
    pub schema_id: String,
    /// 改善する Concrete のファイルの path。
    pub concrete_path: String,
    pub next: String,
    /// `next` がツールの呼び出し（MCP）のとき true。
    pub mcp: bool,
    /// 文書の目的（ルートの x-prompt の meaning）。
    pub purpose: String,
    pub positions: Vec<ImprovementPosition>,
    pub skipped: Vec<SkippedText>,
    /// JSON Patch の最小の例。JSON の文字列。
    pub example: String,
}

impl ImprovementRequest {
    /// テンプレートへ渡す値。
    pub fn to_json(&self) -> Value {
        json!({
            "schema_id": self.schema_id,
            "concrete_path": self.concrete_path,
            "next": self.next,
            "mcp": self.mcp,
            "purpose": self.purpose,
            "positions": self.positions.iter().map(|position| json!({
                "keyword_location": position.keyword_location,
                "meaning": position.meaning,
                "rules": position.rules.iter().map(RuleSection::to_json).collect::<Vec<_>>(),
                "concrete_violated": position.concrete_violated.iter().map(ImprovementFinding::to_json).collect::<Vec<_>>(),
                "unverified": position.unverified.iter().map(ImprovementFinding::to_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "skipped": self.skipped.iter().map(|skipped| json!({
                "path": skipped.path,
                "why": skipped.why,
            })).collect::<Vec<_>>(),
            "example": self.example,
        })
    }
}
