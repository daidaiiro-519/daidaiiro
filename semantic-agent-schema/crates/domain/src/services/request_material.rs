use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::aggregates::document::document::Document;
use crate::failure::{ErrorCode, Failure};
use crate::values::concrete::RulePair;
use crate::values::hash::ContentHash;
use crate::values::judgment::JudgedBy;
use crate::values::pointer::Pointer;
use crate::values::reason::Reason;
use crate::values::related_field::RelatedField;
use crate::values::request_material::{
    JudgmentRequest, RelatedValue, RuleSection, TargetText, UpdateRequest, UpdateStep,
    ViolationText, related_fields_of,
};

/// 値を 1 行にしたときの、文字数の上限。超えたぶんは省き、ファイルを開いて読むよう書き足す。
const SHOWN_CHARS: usize = 400;

/// 文書に無い位置の値の書き方。
const ABSENT: &str = "（文書に無い）";

/// rule 1 件と、それを持つ欄の意味。x-prompt の JSON から application が引いて渡す。
#[derive(Debug, Clone, Copy)]
pub struct RuleSource<'a> {
    pub meaning: &'a str,
    pub rule: &'a Value,
}

/// 材料に添える文書の事実。application が記録から読んで渡し、サービスは受け取った値で決める。
pub struct MaterialContext<'a, F: Fn(&Pointer) -> Option<Reason>> {
    /// 文書の目的（ルートの x-prompt の meaning）。
    pub purpose: &'a str,
    /// いまの内容。位置ごとの値はここから読む。
    pub document: &'a Document,
    /// 位置の最後の change の理由。
    pub change_reason: F,
}

/// 判定の依頼の、組以外の部分。
pub struct JudgmentHead {
    pub path: String,
    pub content_hash: ContentHash,
    pub next: String,
    pub mcp: bool,
    /// 値が変わらず、記録の判定を引き継いでいる組の数。
    pub carried: usize,
}

/// 直す依頼の、位置 ・ 違反 ・ rule 以外の部分。
pub struct UpdateHead {
    pub path: String,
    pub next: String,
    pub mcp: bool,
}

/// 直す対象の違反 1 件。
pub struct ViolationInput {
    /// 機械的な違反は違反したキーワードの位置、AI の判定の違反は rule の id。
    pub rule: String,
    pub instance_location: Pointer,
    pub by: JudgedBy,
    pub reason: String,
    /// 直すのに見る値の位置（ルートからの位置）。
    pub related_fields: Vec<Pointer>,
}

/// 直すときに守る rule と、それを当てる位置。
pub struct RuleUse<'a> {
    pub source: RuleSource<'a>,
    pub location: &'a Pointer,
}

/// 依頼の材料を作る。判定の依頼と直す依頼に、文書の目的 ・ 対象と関連する欄のいまの値 ・ 位置の最後の変更の理由を添える。
/// 文書全体を見ないと決められない位置（ルート）には、値を添えない。ファイルを開いて読むよう、text に書く側が使う印を付ける。
/// ポートは呼ばない。読んだ値は引数で受け取る。
pub fn judgment_material<'a, F, G>(
    head: JudgmentHead,
    context: &MaterialContext<'_, F>,
    pairs: &[RulePair],
    find_rule: G,
) -> Result<JudgmentRequest, Failure>
where
    F: Fn(&Pointer) -> Option<Reason>,
    G: Fn(&str) -> Option<RuleSource<'a>>,
{
    let mut rules: Vec<RuleSection> = Vec::new();
    // rule の id から節の位置。組ごとに節と rule を探し直さない。
    let mut index_of: HashMap<&str, usize> = HashMap::new();
    // 節ごとに、足した位置。同じ位置を 1 度だけにする判定を、位置の数に依らず一定の時間で行う。
    let mut added: HashSet<(usize, &str)> = HashSet::with_capacity(pairs.len());
    for pair in pairs {
        let index = match index_of.get(pair.rule_id()) {
            Some(index) => *index,
            None => {
                let source = find_rule(pair.rule_id()).ok_or_else(|| {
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
                rules.push(RuleSection::from_rule(source.rule, source.meaning));
                index_of.insert(pair.rule_id(), rules.len() - 1);
                rules.len() - 1
            }
        };
        let location = pair.instance_location().as_str();
        if added.insert((index, location)) {
            let related = rules[index].related_fields.clone();
            let target = target_text(context, pair.instance_location(), &related)?;
            rules[index].add_target(target);
        }
    }
    let example = pairs.first().map_or_else(String::new, |pair| {
        JudgmentRequest::example_of(
            head.content_hash.as_str(),
            pair.rule_id(),
            pair.instance_location().as_str(),
        )
    });
    Ok(JudgmentRequest {
        path: head.path,
        content_hash: head.content_hash.as_str().to_owned(),
        next: head.next,
        mcp: head.mcp,
        purpose: context.purpose.to_owned(),
        pair_count: pairs.len(),
        carried: head.carried,
        rules,
        example,
    })
}

/// 直す依頼の材料を作る。`steps` は直す位置とその欄の意味、`rule_uses` は守る rule と当てる位置。
pub fn update_material<F>(
    head: UpdateHead,
    context: &MaterialContext<'_, F>,
    steps: Vec<(Pointer, String)>,
    violations: &[ViolationInput],
    rule_uses: &[RuleUse<'_>],
) -> Result<UpdateRequest, Failure>
where
    F: Fn(&Pointer) -> Option<Reason>,
{
    let mut sections: Vec<RuleSection> = Vec::new();
    for rule_use in rule_uses {
        let id = rule_use
            .source
            .rule
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let index = match sections.iter().position(|section| section.id == id) {
            Some(index) => index,
            None => {
                sections.push(RuleSection::from_rule(
                    rule_use.source.rule,
                    rule_use.source.meaning,
                ));
                sections.len() - 1
            }
        };
        let related = related_fields_of(rule_use.source.rule);
        if !sections[index]
            .targets
            .iter()
            .any(|known| known.location == rule_use.location.as_str())
        {
            let target = target_text(context, rule_use.location, &related)?;
            sections[index].add_target(target);
        }
    }
    let example =
        UpdateRequest::example_of(steps.first().map_or("", |(location, _)| location.as_str()));
    Ok(UpdateRequest {
        path: head.path,
        next: head.next,
        mcp: head.mcp,
        purpose: context.purpose.to_owned(),
        steps: steps
            .into_iter()
            .map(|(location, meaning)| UpdateStep {
                instance_location: location.as_str().to_owned(),
                meaning,
            })
            .collect(),
        violations: violations
            .iter()
            .map(|violation| ViolationText {
                rule: violation.rule.clone(),
                instance_location: violation.instance_location.as_str().to_owned(),
                by: violation.by.as_str().to_owned(),
                reason: violation.reason.clone(),
                related_fields: violation
                    .related_fields
                    .iter()
                    .map(|field| field.as_str().to_owned())
                    .collect(),
            })
            .collect(),
        rules: sections,
        example,
    })
}

/// 位置 1 件の材料。いまの値 ・ 関連する欄のいまの値 ・ 最後の変更の理由を添える。
/// `related_fields` は rule に書かれたまま（相対 JSON Pointer を含む）で、`location` から解決する。
pub fn target_text<F>(
    context: &MaterialContext<'_, F>,
    location: &Pointer,
    related_fields: &[String],
) -> Result<TargetText, Failure>
where
    F: Fn(&Pointer) -> Option<Reason>,
{
    let mut target = TargetText::at(location.as_str());
    target.change_reason =
        (context.change_reason)(location).map(|reason| reason.as_str().to_owned());
    if location.as_str().is_empty() {
        target.whole_document = true;
        return Ok(target);
    }
    let root = context.document.json()?;
    target.value = Some(shown(root.pointer(location.as_str())));
    target.related = related_fields
        .iter()
        .filter_map(|text| RelatedField::new(text).ok())
        .filter_map(|field| {
            field.resolve(location).map(|resolved| RelatedValue {
                pointer: resolved.as_str().to_owned(),
                value: shown(root.pointer(resolved.as_str())),
            })
        })
        .collect();
    Ok(target)
}

/// 値を 1 行の JSON にする。長いときは先頭だけにして、ファイルを開くよう書き足す。無ければ「文書に無い」。
pub(crate) fn shown(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return ABSENT.to_owned();
    };
    let text = value.to_string();
    if text.chars().count() <= SHOWN_CHARS {
        return text;
    }
    let head: String = text.chars().take(SHOWN_CHARS).collect();
    format!("{head}…（長いので途中まで。ファイルを開いて読む）")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::values::path::Path;

    fn document() -> Document {
        Document::new(
            Path::new("a.json").unwrap(),
            br#"{"start":"2026-02-01","end":"2026-03-01","long":"x"}"#.to_vec(),
        )
    }

    fn rule() -> Value {
        json!({
            "id": "after",
            "rule": "終わりは始まりより後",
            "why": "期間",
            "related_fields": ["/start"],
            "bad": [],
            "good": []
        })
    }

    fn pair(rule: &str, location: &str) -> RulePair {
        RulePair::new(rule.to_owned(), Pointer::new(location).unwrap())
    }

    fn head() -> JudgmentHead {
        JudgmentHead {
            path: "a.json".to_owned(),
            content_hash: ContentHash::of(b"x"),
            next: "next".to_owned(),
            mcp: false,
            carried: 0,
        }
    }

    fn made(pairs: &[RulePair], reasons: &HashMap<String, String>) -> JudgmentRequest {
        let rule = rule();
        let doc = document();
        let context = MaterialContext {
            purpose: "計画",
            document: &doc,
            change_reason: |location: &Pointer| {
                reasons
                    .get(location.as_str())
                    .map(|text| Reason::new(text.clone()))
            },
        };
        judgment_material(head(), &context, pairs, |_| {
            Some(RuleSource {
                meaning: "終わりの日",
                rule: &rule,
            })
        })
        .unwrap()
    }

    #[test]
    fn 材料は_文書の目的と_位置のいまの値と_関連する欄のいまの値を持つ() {
        let request = made(&[pair("after", "/end")], &HashMap::new());
        let target = &request.rules[0].targets[0];
        assert_eq!(request.purpose, "計画");
        assert_eq!(target.value.as_deref(), Some("\"2026-03-01\""));
        assert_eq!(
            target.related,
            [RelatedValue {
                pointer: "/start".to_owned(),
                value: "\"2026-02-01\"".to_owned()
            }]
        );
    }

    #[test]
    fn 位置の最後の変更の理由が材料に入る() {
        let reasons = HashMap::from([("/end".to_owned(), "終わりを延ばす".to_owned())]);
        let request = made(&[pair("after", "/end")], &reasons);
        assert_eq!(
            request.rules[0].targets[0].change_reason.as_deref(),
            Some("終わりを延ばす")
        );
    }

    #[test]
    fn 理由の記録が無い位置は_変更の理由を持たない() {
        let request = made(&[pair("after", "/end")], &HashMap::new());
        assert_eq!(request.rules[0].targets[0].change_reason, None);
    }

    #[test]
    fn ルートに置いた_rule_は_値を添えず_文書を開くための印を持つ() {
        let request = made(&[pair("after", "")], &HashMap::new());
        let target = &request.rules[0].targets[0];
        assert_eq!(
            (
                target.whole_document,
                target.value.clone(),
                target.related.len()
            ),
            (true, None, 0)
        );
    }

    #[test]
    fn 文書に無い位置の値は_無いと書く() {
        let request = made(&[pair("after", "/gone")], &HashMap::new());
        assert_eq!(request.rules[0].targets[0].value.as_deref(), Some(ABSENT));
    }

    #[test]
    fn 長い値は_途中まで書いて_ファイルを開くよう書き足す() {
        let long = "あ".repeat(SHOWN_CHARS + 1);
        let doc = Document::new(
            Path::new("a.json").unwrap(),
            json!({ "long": long }).to_string().into_bytes(),
        );
        let context = MaterialContext {
            purpose: "",
            document: &doc,
            change_reason: |_: &Pointer| None,
        };
        let target = target_text(&context, &Pointer::new("/long").unwrap(), &[]).unwrap();
        assert!(target.value.unwrap().ends_with("ファイルを開いて読む）"));
    }

    #[test]
    fn 同じ位置は_rule_ごとに1度だけ_件数は組の数() {
        let request = made(
            &[pair("after", "/end"), pair("after", "/end")],
            &HashMap::new(),
        );
        assert_eq!((request.rules[0].targets.len(), request.pair_count), (1, 2));
    }

    #[test]
    fn rule_が見つからなければ_convention_violation() {
        let doc = document();
        let context = MaterialContext {
            purpose: "",
            document: &doc,
            change_reason: |_: &Pointer| None,
        };
        let failure =
            judgment_material(head(), &context, &[pair("zz", "/end")], |_| None).unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ConventionViolation);
    }

    #[test]
    fn 相対の関連する欄は_組の位置から解決して並べる() {
        let rule = json!({"id": "r", "rule": "r", "why": "w", "related_fields": ["1/start"]});
        let doc = Document::new(
            Path::new("a.json").unwrap(),
            br#"{"start":"s","end":"e"}"#.to_vec(),
        );
        let context = MaterialContext {
            purpose: "",
            document: &doc,
            change_reason: |_: &Pointer| None,
        };
        let target = target_text(
            &context,
            &Pointer::new("/end").unwrap(),
            &related_fields_of(&rule),
        )
        .unwrap();
        assert_eq!(target.related[0].pointer, "/start");
    }

    #[test]
    fn 直す依頼の材料は_違反と_守る_rule_と_位置の値を持つ() {
        let rule = rule();
        let doc = document();
        let context = MaterialContext {
            purpose: "計画",
            document: &doc,
            change_reason: |_: &Pointer| None,
        };
        let end = Pointer::new("/end").unwrap();
        let request = update_material(
            UpdateHead {
                path: "a.json".to_owned(),
                next: "n".to_owned(),
                mcp: false,
            },
            &context,
            vec![(end.clone(), "終わりの日".to_owned())],
            &[ViolationInput {
                rule: "after".to_owned(),
                instance_location: end.clone(),
                by: JudgedBy::Ai,
                reason: "前".to_owned(),
                related_fields: vec![Pointer::new("/start").unwrap()],
            }],
            &[RuleUse {
                source: RuleSource {
                    meaning: "終わりの日",
                    rule: &rule,
                },
                location: &end,
            }],
        )
        .unwrap();
        assert_eq!(
            (
                request.purpose.as_str(),
                request.violations[0].by.as_str(),
                request.rules[0].targets[0].value.as_deref()
            ),
            ("計画", "ai", Some("\"2026-03-01\""))
        );
    }
}
