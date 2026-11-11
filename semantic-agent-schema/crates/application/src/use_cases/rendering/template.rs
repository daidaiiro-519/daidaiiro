//! テンプレートが読む欄を、描く前に、Concrete とデザイントークンに照らす（静的な確認）。
//! テンプレートの構文を読んで欄を集めるのは、テンプレートの処理系を持つ adapters（`PageTemplates`）の仕事で、
//! ここは集めた欄が在るかを確かめる。

use std::fmt;

use semantic_agent_schema_domain::{ErrorCode, Failure, Path};
use serde_json::Value;

/// テンプレートのファイル 1 つ。path は失敗の文面に入れる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateSource {
    pub path: Path,
    pub text: String,
}

/// 欄をたどり始める所。テンプレートに渡すのは、この 3 つだけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// インスタンス。
    Value,
    /// デザイントークン。
    Tokens,
    /// 変わった位置の一覧。要素は `location` と `op`。
    Changes,
}

impl Root {
    pub fn name(self) -> &'static str {
        match self {
            Root::Value => "value",
            Root::Tokens => "tokens",
            Root::Changes => "changes",
        }
    }
}

/// 欄のたどり方の 1 歩。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// 名前の欄。
    Field(String),
    /// 配列の要素（`for` の 1 つ ・ 添字）。
    Element,
}

/// テンプレート（と、その中の `<script>` の JS）が読む欄 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub root: Root,
    pub steps: Vec<Step>,
    /// テンプレートのファイルの中の行（1 から）。
    pub line: u32,
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.root.name())?;
        self.steps.iter().try_for_each(|step| match step {
            Step::Field(name) => write!(f, ".{name}"),
            Step::Element => f.write_str("[]"),
        })
    }
}

/// テンプレートの静的な読み取りの結果。構文の誤りは、結果でなく失敗（`template_invalid`）で返す。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TemplateAnalysis {
    /// 読む欄。
    pub references: Vec<Reference>,
    /// 渡していない名前（`value` ・ `tokens` ・ テンプレートの中で作った名前のどれでもない名前）と、その行。
    pub unknown_names: Vec<(String, u32)>,
    /// `<script>` と `<style>` の中に値を差し込んだ所の行。
    pub injections: Vec<Injection>,
}

/// 値を差し込んではいけない所への差し込み 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Injection {
    /// `script` か `style`。
    pub element: String,
    pub line: u32,
}

/// 集めた欄を、`value`（Concrete のルートのスキーマ）と `tokens`（解いたデザイントークンの木）に照らし、
/// 無い欄ごとの `template_reference_missing` を返す。無い欄の下を読む欄は、同じ無い欄として 1 つにまとめる。
/// `definitions` は、Concrete が `$ref` で参照する定義（`$id` と中身）。
pub(super) fn check_references(
    template: &TemplateSource,
    analysis: &TemplateAnalysis,
    concrete: &Value,
    definitions: &[Value],
    tokens: &Value,
) -> Vec<Failure> {
    let mut seen: Vec<(String, u32)> = Vec::new();
    let mut failures = Vec::new();
    for reference in &analysis.references {
        let missing = match reference.root {
            Root::Value => missing_in_schema(concrete, concrete, definitions, &reference.steps),
            Root::Tokens => missing_in_tokens(tokens, &reference.steps),
            Root::Changes => missing_in_changes(&reference.steps),
        };
        let Some(position) = missing else {
            continue;
        };
        let first = Reference {
            root: reference.root,
            steps: reference.steps[..(position + 1).min(reference.steps.len())].to_vec(),
            line: reference.line,
        };
        let key = (first.to_string(), reference.line);
        if seen.contains(&key) {
            continue;
        }
        let place = match reference.root {
            Root::Value => format!("Concrete {}", concrete["$id"].as_str().unwrap_or_default()),
            Root::Tokens => "デザイントークン".to_owned(),
            Root::Changes => format!("changes（要素の欄は {}）", CHANGE_FIELDS.join(" ・ ")),
        };
        failures.push(
            Failure::new(
                ErrorCode::TemplateReferenceMissing,
                template.path.as_str(),
                format!(
                    "{} の {} 行：{first} は {place} に無い",
                    template.path, reference.line
                ),
                &format!(
                    "{} の {} 行で、{first} を {place} に在る名前に直す",
                    template.path, reference.line
                ),
            )
            .with_line(reference.line),
        );
        seen.push(key);
    }
    failures
}

/// 渡していない名前ごとの `template_reference_missing`。
pub(super) fn unknown_name_failures(
    template: &TemplateSource,
    analysis: &TemplateAnalysis,
) -> Vec<Failure> {
    analysis
        .unknown_names
        .iter()
        .map(|(name, line)| {
            Failure::new(
                ErrorCode::TemplateReferenceMissing,
                template.path.as_str(),
                format!(
                    "{} の {line} 行：{name} は渡していない名前である（渡すのは value ・ tokens ・ changes だけ）",
                    template.path
                ),
                &format!(
                    "{} の {line} 行で、{name} を value ・ tokens ・ changes の欄に直す",
                    template.path
                ),
            )
            .with_line(*line)
        })
        .collect()
}

/// `<script>` と `<style>` への差し込みごとの `template_invalid`。
pub(super) fn injection_failures(
    template: &TemplateSource,
    analysis: &TemplateAnalysis,
) -> Vec<Failure> {
    analysis
        .injections
        .iter()
        .map(|injection| {
            let allowed = match injection.element.as_str() {
                "script" => "<script> の中には何も差し込めない。データは tojson で <script type=\"application/json\"> に入れる",
                _ => "<style> の中に差し込めるのは tokens だけである",
            };
            Failure::new(
                ErrorCode::TemplateInvalid,
                template.path.as_str(),
                format!(
                    "{} の {} 行：<{}> の中に値を差し込んでいる（{allowed}）",
                    template.path, injection.line, injection.element
                ),
                &format!(
                    "{} の {} 行の差し込みを <{}> の外に出す。{allowed}",
                    template.path, injection.line, injection.element
                ),
            )
            .with_line(injection.line)
        })
        .collect()
}

/// `$ref` を、同じスキーマの中か、`definitions` の中の定義へたどる。たどれなければ `None`。
fn follow<'a>(node: &'a Value, root: &'a Value, definitions: &'a [Value]) -> Option<&'a Value> {
    let mut node = node;
    // 参照の輪で止まらないよう、たどる回数を限る
    for _ in 0..16 {
        let Some(reference) = node.get("$ref").and_then(Value::as_str) else {
            return Some(node);
        };
        let (id, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let document = if id.is_empty() || root["$id"].as_str() == Some(id) {
            root
        } else {
            definitions.iter().find(|d| d["$id"].as_str() == Some(id))?
        };
        node = match fragment {
            "" => document,
            pointer => document.pointer(pointer)?,
        };
    }
    None
}

/// 欄の並びを Concrete の properties と items でたどり、無い名前の位置を返す。照らせたなら `None`。
/// properties を持たないサブスキーマ（配列 ・ 文字列 ・ `$ref` をたどれないものなど）の下は、組み込みの読み方があるので照らさない。
fn missing_in_schema(
    node: &Value,
    root: &Value,
    definitions: &[Value],
    steps: &[Step],
) -> Option<usize> {
    let mut node = node;
    for (index, step) in steps.iter().enumerate() {
        let current = follow(node, root, definitions)?;
        node = match step {
            Step::Element => current.get("items").filter(|items| items.is_object())?,
            Step::Field(name) => {
                let properties = current.get("properties").and_then(Value::as_object)?;
                match properties.get(name) {
                    Some(child) => child,
                    None => return Some(index),
                }
            }
        };
    }
    None
}

/// 欄の並びをデザイントークンの木でたどり、無い名前の位置を返す。照らせたなら `None`。
fn missing_in_tokens(tokens: &Value, steps: &[Step]) -> Option<usize> {
    let mut node = tokens;
    for (index, step) in steps.iter().enumerate() {
        let (Step::Field(name), Some(object)) = (step, node.as_object()) else {
            // 文字列や数の下は、組み込みの読み方があるので照らさない
            return None;
        };
        match object.get(name) {
            Some(child) => node = child,
            None => return Some(index),
        }
    }
    None
}

/// `changes` の要素が持つ欄。
const CHANGE_FIELDS: [&str; 2] = ["location", "op"];

/// 欄の並びを `changes`（要素は `location` と `op`）でたどり、無い名前の位置を返す。照らせたなら `None`。
fn missing_in_changes(steps: &[Step]) -> Option<usize> {
    let skip = usize::from(matches!(steps.first(), Some(Step::Element)));
    match steps.get(skip) {
        Some(Step::Field(name)) if !CHANGE_FIELDS.contains(&name.as_str()) => Some(skip),
        _ => None,
    }
}

/// Concrete のルートのスキーマの x-view。無ければ `None`。
pub(super) fn view_of(concrete: &Value) -> Option<&str> {
    concrete.get("x-view").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source() -> TemplateSource {
        TemplateSource {
            path: Path::new("design/templates/t.html").unwrap(),
            text: String::new(),
        }
    }

    fn concrete() -> Value {
        json!({
            "$id": "urn:example:minutes:v1",
            "properties": {
                "title": {"type": "string"},
                "decisions": {"type": "array", "items": {"type": "object", "properties": {"text": {"type": "string"}, "owner": {"type": "string"}}}},
                "meta": {"$ref": "#/$defs/meta"},
            },
            "$defs": {"meta": {"type": "object", "properties": {"author": {"type": "string"}}}},
        })
    }

    fn tokens() -> Value {
        json!({"space": {"small": {"value": 4, "unit": "px", "css": "4px"}}})
    }

    fn value_ref(steps: Vec<Step>, line: u32) -> Reference {
        Reference {
            root: Root::Value,
            steps,
            line,
        }
    }

    fn field(name: &str) -> Step {
        Step::Field(name.to_owned())
    }

    /// 欄を照らして、無い欄の（文字列, 行）を返す。
    fn missing(references: Vec<Reference>) -> Vec<(String, Option<u32>)> {
        let analysis = TemplateAnalysis {
            references,
            ..TemplateAnalysis::default()
        };
        check_references(&source(), &analysis, &concrete(), &[], &tokens())
            .iter()
            .map(|f| (f.message().to_owned(), f.line()))
            .map(|(message, line)| {
                (
                    message.split("：").nth(1).unwrap_or_default().to_owned(),
                    line,
                )
            })
            .collect()
    }

    #[test]
    fn 在る欄は通る() {
        let found = missing(vec![
            value_ref(vec![field("title")], 1),
            value_ref(vec![field("decisions"), Step::Element, field("owner")], 2),
            value_ref(vec![field("meta"), field("author")], 3),
            Reference {
                root: Root::Tokens,
                steps: vec![field("space"), field("small"), field("value")],
                line: 4,
            },
        ]);
        assert_eq!(found, Vec::<(String, Option<u32>)>::new());
    }

    #[test]
    fn 無い欄は_行つきで返る() {
        let found = missing(vec![value_ref(vec![field("titel")], 3)]);
        assert_eq!(
            found,
            vec![(
                "value.titel は Concrete urn:example:minutes:v1 に無い".to_owned(),
                Some(3)
            )]
        );
    }

    #[test]
    fn 配列の要素の無い欄も_返る() {
        let found = missing(vec![value_ref(
            vec![field("decisions"), Step::Element, field("txt")],
            5,
        )]);
        assert_eq!(
            found,
            vec![(
                "value.decisions[].txt は Concrete urn:example:minutes:v1 に無い".to_owned(),
                Some(5)
            )]
        );
    }

    #[test]
    fn 参照先の定義の中の無い欄も_返る() {
        let found = missing(vec![value_ref(vec![field("meta"), field("editor")], 2)]);
        assert_eq!(
            found,
            vec![(
                "value.meta.editor は Concrete urn:example:minutes:v1 に無い".to_owned(),
                Some(2)
            )]
        );
    }

    #[test]
    fn トークンに無い欄は_デザイントークンに無いと返る() {
        let found = missing(vec![Reference {
            root: Root::Tokens,
            steps: vec![field("space"), field("huge"), field("value")],
            line: 1,
        }]);
        assert_eq!(
            found,
            vec![(
                "tokens.space.huge は デザイントークン に無い".to_owned(),
                Some(1)
            )]
        );
    }

    #[test]
    fn 無い欄の下を読む欄は_同じ行なら_1つにまとまる() {
        let found = missing(vec![
            value_ref(vec![field("titel")], 1),
            value_ref(vec![field("titel"), field("length")], 1),
        ]);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn 文字列の下の組み込みの読み方は_照らさない() {
        let found = missing(vec![value_ref(vec![field("title"), field("length")], 1)]);
        assert_eq!(found, Vec::<(String, Option<u32>)>::new());
    }

    #[test]
    fn 参照の表示は_value_と_要素の記号で書く() {
        let reference = value_ref(vec![field("decisions"), Step::Element, field("text")], 1);
        assert_eq!(reference.to_string(), "value.decisions[].text");
    }
}
