//! prompt の text（Markdown）の試験。代役のデータ（依頼の材料）を、組み込みのテンプレートで描画して確かめる。
//! スキーマ由来の値に記号（# | ` 改行 {{）が入っても、見出し ・ 一覧 ・ コード枠が崩れないことを確かめる。

use semantic_agent_schema_adapters::outbound::prompt_texts::MarkdownTexts;
use semantic_agent_schema_adapters::outbound::templates::Templates;
use semantic_agent_schema_application::ports::PromptTexts;
use semantic_agent_schema_domain::{
    ErrorCode, ExampleText, GenerationRequest, GenerationStep, ImprovementFinding,
    ImprovementPosition, ImprovementRequest, JudgmentRequest, RelatedValue, RuleSection,
    SkippedText, TargetText, UpdateRequest, UpdateStep, ViolationText,
};

const HASH: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NEXT: &str = "semantic-agent-schema validate memo.json --schemas schemas --judgments '<response の形に従う JSON>'";

fn texts() -> MarkdownTexts {
    MarkdownTexts::new().unwrap()
}

fn rule(id: &str) -> RuleSection {
    RuleSection {
        id: id.to_owned(),
        rule: "題名は 20 文字以内にする".to_owned(),
        why: "一覧で読めるようにするため".to_owned(),
        meaning: "メモの題名".to_owned(),
        targets: vec![TargetText::at("/title")],
        related_fields: Vec::new(),
        good: vec![ExampleText {
            value: "\"定例会議\"".to_owned(),
            related: Vec::new(),
        }],
        bad: Vec::new(),
    }
}

fn judgment(rules: Vec<RuleSection>, carried: usize) -> JudgmentRequest {
    JudgmentRequest {
        path: "memo.json".to_owned(),
        content_hash: HASH.to_owned(),
        next: NEXT.to_owned(),
        mcp: false,
        purpose: "会議のメモ".to_owned(),
        pair_count: rules.iter().map(|rule| rule.targets.len()).sum(),
        carried,
        rules,
        example: "{\n  \"hash\": \"x\"\n}".to_owned(),
    }
}

fn judgment_text(request: &JudgmentRequest) -> String {
    texts().judgment_request(request).unwrap()
}

fn update(
    violations: Vec<ViolationText>,
    steps: Vec<UpdateStep>,
    rules: Vec<RuleSection>,
) -> UpdateRequest {
    UpdateRequest {
        path: "memo.json".to_owned(),
        next: "semantic-agent-schema update memo.json --schemas schemas --patch '<response の形に従う JSON Patch>'".to_owned(),
        mcp: false,
        purpose: "会議のメモ".to_owned(),
        steps,
        violations,
        rules,
        example: "[]".to_owned(),
    }
}

fn step(location: &str) -> UpdateStep {
    UpdateStep {
        instance_location: location.to_owned(),
        meaning: "メモの題名".to_owned(),
    }
}

fn violation(by: &str, rule: &str, reason: &str) -> ViolationText {
    ViolationText {
        rule: rule.to_owned(),
        instance_location: "/title".to_owned(),
        by: by.to_owned(),
        reason: reason.to_owned(),
        related_fields: Vec::new(),
    }
}

/// 見出し `## ` から次の見出しまで。
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text.find(heading).unwrap();
    let rest = &text[start..];
    let end = rest[heading.len()..]
        .find("\n## ")
        .map_or(rest.len(), |at| at + heading.len() + 1);
    &rest[..end]
}

// ---- 判定の依頼 ----

#[test]
fn 判定の依頼は_先頭の見出しと_読む文書と_判定する組の件数を持つ() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    assert!(text.starts_with("# 判定の依頼（judgment request）\n\n機械の検証は通った。"));
    assert!(
        text.contains(
            "判定する文書は `memo.json` である。判定する組（rule と位置の組）は 1 件ある。"
        )
    );
}

#[test]
fn rule_ごとの節は_rule_理由_欄の意味_位置_満たす例を持つ() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    assert_eq!(
        section(&text, "## `title-short`"),
        "## `title-short`\n\
\n\
- rule: `題名は 20 文字以内にする`\n\
- 理由（why）: `一覧で読めるようにするため`\n\
- この欄の意味（meaning）: `メモの題名`\n\
- 対象の位置（1 件）:\n\
\x20 - `/title`\n\
- 満たす例（good）:\n\
\x20 - `\"定例会議\"`\n\
\n"
    );
}

#[test]
fn 同じ_rule_に当たる位置は_1_つの節にまとめる() {
    let mut grouped = rule("task-verb");
    grouped.targets = vec![
        TargetText::at("/tasks/0/name"),
        TargetText::at("/tasks/1/name"),
    ];
    let text = judgment_text(&judgment(vec![grouped], 0));
    assert!(text.contains("- 対象の位置（2 件）:\n  - `/tasks/0/name`\n  - `/tasks/1/name`\n"));
}

#[test]
fn 違反する例と関連する欄は_あるときだけ出す() {
    let mut full = rule("end-after-start");
    full.related_fields = vec!["/start".to_owned()];
    full.good = vec![ExampleText {
        value: "\"2026-03-01\"".to_owned(),
        related: vec![RelatedValue {
            pointer: "/start".to_owned(),
            value: "\"2026-02-01\"".to_owned(),
        }],
    }];
    full.bad = vec![ExampleText {
        value: "\"2026-01-01\"".to_owned(),
        related: Vec::new(),
    }];
    let with = judgment_text(&judgment(vec![full], 0));
    assert!(with.contains(
        "- 関連する欄（related_fields。この欄の値も読む）:\n  - `/start`\n- 満たす例（good）:\n  - `\"2026-03-01\"`\n    - related: `/start` = `\"2026-02-01\"`\n- 違反する例（bad）:\n  - `\"2026-01-01\"`\n"
    ));
}

#[test]
fn 相対_json_pointer_の関連する欄には_対象の位置から数える注を添える() {
    let mut relative = rule("end-after-start");
    relative.related_fields = vec!["1/start".to_owned(), "/title".to_owned()];
    let text = judgment_text(&judgment(vec![relative], 0));
    assert!(text.contains(
        "- 関連する欄（related_fields。この欄の値も読む）:\n  - `1/start`（相対 JSON Pointer。対象の位置から数える）\n  - `/title`\n"
    ));
}

#[test]
fn 違反する例と関連する欄が空なら_節ごと出さない() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    assert!(!text.contains("違反する例（bad）") && !text.contains("関連する欄（related_fields"));
}

#[test]
fn 引き継いでいる組があるときだけ_引き継ぎの文を出す() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 2));
    assert!(text.contains("判定済みで値が変わっていない組は含めない（引き継いでいる）。\n"));
}

#[test]
fn 引き継いでいる組が無ければ_引き継ぎの文を出さない() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    assert!(!text.contains("引き継いでいる"));
}

#[test]
fn 返し方は_contenthash_を一字も変えずに書き_verdict_の意味と_次のコマンドを持つ() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    let how = section(&text, "## 返し方");
    assert!(how.contains(&format!(
        "判定した文書の contentHash `{HASH}` を、一字も変えずに response の `contentHash` へ写す。"
    )));
    assert!(how.contains("   - `verified`: rule を満たす\n   - `violated`: rule に違反する\n   - `unverified`: この x-prompt（rule と例）からは決められない。何が決まらないかを reason に書く\n"));
    assert!(how.contains(
        "4. `reason` は、値を引用し、rule を満たすかに「はい ・ いいえ」で答え、根拠を書く。"
    ));
    assert!(how.contains(&format!("```sh\n{NEXT}\n```\n")));
}

// ---- 差し込む値の安全 ----

fn hostile(value: &str) -> RuleSection {
    let mut hostile = rule("title-short");
    hostile.rule = value.to_owned();
    hostile
}

#[test]
fn 値の中の記号は_インラインコードに包まれ_見出しにならない() {
    let text = judgment_text(&judgment(vec![hostile("# 見出し | 表 {{ x }} {% y %}")], 0));
    assert!(text.contains("- rule: `# 見出し | 表 {{ x }} {% y %}`\n"));
}

#[test]
fn 値の中のバッククォートは_囲みのバッククォートを増やして包む() {
    let text = judgment_text(&judgment(vec![hostile("a`b``c")], 0));
    assert!(text.contains("- rule: ```a`b``c```\n"));
}

#[test]
fn 値がバッククォートで始まり終わるときは_囲みとの間に空白を挟む() {
    let text = judgment_text(&judgment(vec![hostile("`x`")], 0));
    assert!(text.contains("- rule: `` `x` ``\n"));
}

#[test]
fn 値に改行があれば_一覧の項目の中のコード枠に包む() {
    let text = judgment_text(&judgment(vec![hostile("一行目\n\n# 二行目")], 0));
    assert!(text.contains("- rule:\n\n  ```\n  一行目\n\n  # 二行目\n  ```\n- 理由（why）:"));
}

#[test]
fn 値にコード枠の囲みがあれば_枠のバッククォートをそれより長くする() {
    let text = judgment_text(&judgment(vec![hostile("前\n```\n後")], 0));
    assert!(text.contains("- rule:\n\n  ````\n  前\n  ```\n  後\n  ````\n"));
}

#[test]
fn 値に記号があっても_ほかの節は変わらない() {
    let benign = judgment_text(&judgment(vec![rule("title-short")], 1));
    let hostile = judgment_text(&judgment(vec![hostile("前\n```\n# 後 | {{")], 1));
    assert_eq!(
        (
            section(&benign, "## 返し方"),
            benign.split("## `title-short`").next().unwrap(),
        ),
        (
            section(&hostile, "## 返し方"),
            hostile.split("## `title-short`").next().unwrap(),
        )
    );
}

#[test]
fn rule_の_id_に改行や記号があっても_見出しは_1_行のコードのまま() {
    let text = judgment_text(&judgment(vec![rule("a\n# b`c")], 0));
    assert!(text.contains("\n## ``a # b`c``\n"));
}

#[test]
fn 位置と例の値の記号も_包んで差し込む() {
    let mut odd = rule("title-short");
    odd.targets = vec![TargetText::at("/a|b"), TargetText::at("/c`d")];
    odd.good = vec![ExampleText {
        value: "\"# x\"".to_owned(),
        related: Vec::new(),
    }];
    let text = judgment_text(&judgment(vec![odd], 0));
    assert!(text.contains("  - `/a|b`\n  - ``/c`d``\n- 満たす例（good）:\n  - `\"# x\"`\n"));
}

// ---- 直す依頼 ----

#[test]
fn 直す依頼は_違反の一覧と直す位置と守る_rule_と返し方を持つ() {
    let request = update(
        vec![violation("ai", "title-short", "長すぎる")],
        vec![step("/title")],
        vec![rule("title-short")],
    );
    let text = texts().update_request(&request).unwrap();
    assert!(text.starts_with("# 直す依頼（update request）\n\n## この文書の目的\n\n- `会議のメモ`\n\n直す文書は `memo.json` である。下の違反を直す。"));
    assert!(text.contains("## 違反（1 件）\n\n### 1. `/title`\n\n- 判定した者: AI の判定\n- 違反した rule: `title-short`\n- 理由（reason）: `長すぎる`\n"));
    assert!(text.contains("## 直す位置\n\n- `/title` の欄の意味（meaning）: `メモの題名`\n"));
    assert!(text.contains("## 守る rule: `title-short`\n"));
    assert!(text.contains("## 返し方\n"));
}

#[test]
fn 機械的な違反は_キーワードの位置で示し_rule_の節を持たない() {
    let request = update(
        vec![violation(
            "machine",
            "urn:x#/properties/title/minLength",
            "minLength: got 0, want 1",
        )],
        vec![step("/title")],
        Vec::new(),
    );
    let text = texts().update_request(&request).unwrap();
    assert!(text.contains("- 判定した者: 機械的な検証\n- 違反したキーワードの位置: `urn:x#/properties/title/minLength`\n"));
    assert!(!text.contains("守る rule:"));
}

#[test]
fn 違反が無い直す依頼は_違反の節を出さず_位置の欄の_rule_を示す() {
    let request = update(Vec::new(), vec![step("/title")], vec![rule("title-short")]);
    let text = texts().update_request(&request).unwrap();
    assert!(text.contains("下の位置の値を、欄の意味と rule に従って直す。"));
    assert!(!text.contains("## 違反"));
}

#[test]
fn 違反の理由の記号は_直す依頼でも包んで差し込む() {
    let request = update(
        vec![violation("ai", "title-short", "# 長い\n```\n| x")],
        vec![step("/title")],
        Vec::new(),
    );
    let text = texts().update_request(&request).unwrap();
    assert!(text.contains("- 理由（reason）:\n\n  ````\n  # 長い\n  ```\n  | x\n  ````\n"));
}

#[test]
fn 直す依頼でも_関連する欄を一覧にする() {
    let mut related = violation("ai", "end-after-start", "前だった");
    related.related_fields = vec!["/start".to_owned()];
    let request = update(vec![related], vec![step("/end")], Vec::new());
    let text = texts().update_request(&request).unwrap();
    assert!(text.contains("- 関連する欄（この欄の値も読む）:\n  - `/start`\n"));
}

// ---- 処理系 ----

#[test]
fn 無い名前のテンプレートを引くと_template_invalid_で失敗する() {
    let failure = Templates::built_in()
        .unwrap()
        .render("none.md.j2", &())
        .unwrap_err();
    assert_eq!(failure.code(), ErrorCode::TemplateInvalid);
}

// ---- 文書の目的 ・ 位置ごとのいまの値 ・ 変更の理由 ----

fn with_target(target: TargetText) -> JudgmentRequest {
    let mut section = rule("end-after-start");
    section.targets = vec![target];
    judgment(vec![section], 0)
}

fn filled_target() -> TargetText {
    TargetText {
        location: "/end".to_owned(),
        value: Some("\"2026-03-01\"".to_owned()),
        whole_document: false,
        related: vec![RelatedValue {
            pointer: "/start".to_owned(),
            value: "\"2026-02-01\"".to_owned(),
        }],
        change_reason: Some("終わりを延ばす".to_owned()),
    }
}

#[test]
fn 判定の依頼は_文書の目的の節を先頭の説明のあとに持つ() {
    let text = judgment_text(&judgment(vec![rule("title-short")], 0));
    assert!(text.contains("## この文書の目的\n\n- `会議のメモ`\n"));
}

#[test]
fn 位置ごとに_いまの値と_関連する欄のいまの値と_変更の理由を並べる() {
    let text = judgment_text(&with_target(filled_target()));
    assert!(text.contains(
        "- 対象の位置（1 件）:\n  - `/end`\n    - いまの値: `\"2026-03-01\"`\n    - 関連する欄 `/start` のいまの値: `\"2026-02-01\"`\n    - 変更の理由: `終わりを延ばす`\n"
    ));
}

#[test]
fn 値を添えたので_文書を開かなくてよいと書く() {
    let text = judgment_text(&with_target(filled_target()));
    assert!(text.contains("判定に要る値は添えたので、文書を開かなくてよい。"));
}

#[test]
fn 変更の理由が無い位置は_変更の理由の行を出さない() {
    let mut target = filled_target();
    target.change_reason = None;
    let text = judgment_text(&with_target(target));
    assert!(!text.contains("変更の理由: "));
}

#[test]
fn 文書全体を見て決める位置は_値を添えず_ファイルを開いて読むよう書く() {
    let mut target = TargetText::at("");
    target.whole_document = true;
    let text = judgment_text(&with_target(target));
    assert!(text.contains(
        "- いまの値: 文書全体を見て決める rule なので、値は添えない。ファイルを開いて読む\n"
    ));
}

#[test]
fn 値の記号は_いまの値でも包んで差し込む() {
    let mut target = filled_target();
    target.value = Some("\"# x\\n```\"".to_owned());
    let text = judgment_text(&with_target(target));
    assert!(
        text.contains("    - いまの値: `\"# x\\n```\"`\n")
            || text.contains("    - いまの値: ````\"# x\\n```\"````\n")
    );
}

#[test]
fn 文書の目的が無ければ_書かれていないと書く() {
    let mut request = judgment(vec![rule("title-short")], 0);
    request.purpose = String::new();
    let text = judgment_text(&request);
    assert!(
        text.contains("## この文書の目的\n\nルートの x-prompt に、文書の目的は書かれていない。\n")
    );
}

#[test]
fn 直す依頼も_文書の目的と_位置ごとのいまの値を持つ() {
    let mut section = rule("title-short");
    section.targets = vec![filled_target()];
    let request = update(Vec::new(), vec![step("/end")], vec![section]);
    let text = texts().update_request(&request).unwrap();
    assert!(text.contains("    - いまの値: `\"2026-03-01\"`\n"));
}

// ---- 生成の依頼 ----

fn generation() -> GenerationRequest {
    GenerationRequest {
        path: "memo.json".to_owned(),
        schema_id: "urn:example:memo:v1".to_owned(),
        next:
            "semantic-agent-schema create memo.json --schemas schemas --json '<…>' --reason '<…>'"
                .to_owned(),
        mcp: false,
        purpose: "会議のメモ".to_owned(),
        steps: vec![GenerationStep {
            keyword_location: "#/properties/title".to_owned(),
            title: Some("題名".to_owned()),
            description: None,
            meaning: "メモの題名".to_owned(),
            rules: vec![{
                let mut section = rule("title-short");
                section.targets = Vec::new();
                section
            }],
        }],
        shape: "{\"type\": \"object\"}".to_owned(),
    }
}

#[test]
fn 生成の依頼は_先頭に文書の目的を置き_位置ごとの_x_prompt_を並べる() {
    let text = texts().generation_request(&generation()).unwrap();
    assert!(text.starts_with("# 生成の依頼（generation request）\n\n作る文書は `memo.json`、従う Concrete は `urn:example:memo:v1` である。"));
    assert!(text.contains("## この文書の目的\n\n- `会議のメモ`\n"));
    assert!(text.contains(
        "### 1. `#/properties/title`\n\n- title: `題名`\n- この欄の意味（meaning）: `メモの題名`\n"
    ));
}

#[test]
fn 生成の依頼の_rule_は_位置の件数を持たない() {
    let text = texts().generation_request(&generation()).unwrap();
    assert!(
        text.contains("#### rule: `title-short`\n\n- rule: `題名は 20 文字以内にする`\n")
            && !text.contains("対象の位置")
    );
}

#[test]
fn 生成の依頼は_文書の形と_作成の呼び出しを持つ() {
    let text = texts().generation_request(&generation()).unwrap();
    assert!(text.contains("## 文書の形\n\nx-prompt を除いた JSON Schema である。文書はこの形に従う。\n\n```json\n{\"type\": \"object\"}\n```\n"));
    assert!(text.contains("```sh\nsemantic-agent-schema create memo.json"));
}

// ---- 改善の依頼 ----

fn finding(document: &str, value: Option<&str>, reason: &str) -> ImprovementFinding {
    ImprovementFinding {
        document: document.to_owned(),
        instance_location: "/title".to_owned(),
        rule: "title-short".to_owned(),
        value: value.map(str::to_owned),
        reason: reason.to_owned(),
    }
}

fn improvement(position: ImprovementPosition, skipped: Vec<SkippedText>) -> ImprovementRequest {
    ImprovementRequest {
        schema_id: "urn:example:memo:v1".to_owned(),
        concrete_path: "schemas/memo.json".to_owned(),
        next: "semantic-agent-schema update schemas/memo.json --schemas schemas --patch '<response の形に従う JSON Patch>'".to_owned(),
        mcp: false,
        purpose: "会議のメモ".to_owned(),
        positions: vec![position],
        skipped,
        example: "[\n  {\n    \"op\": \"replace\"\n  }\n]".to_owned(),
    }
}

fn position(
    violated: Vec<ImprovementFinding>,
    unverified: Vec<ImprovementFinding>,
) -> ImprovementPosition {
    ImprovementPosition {
        keyword_location: "#/properties/title".to_owned(),
        meaning: "メモの題名".to_owned(),
        rules: vec![rule("title-short")],
        concrete_violated: violated,
        unverified,
    }
}

fn improvement_text(request: &ImprovementRequest) -> String {
    texts().improvement_request(request).unwrap()
}

#[test]
fn 改善の依頼は_位置ごとにいまの_rule_と集めた判定を並べ_返し方に値の側の問題の扱いを書く() {
    let text = improvement_text(&improvement(
        position(
            vec![finding("schemas/memo.json", None, "業務の言葉でない")],
            vec![finding(
                "memo.json",
                Some("\"会議\""),
                "何の会議か決められない",
            )],
        ),
        Vec::new(),
    ));
    let missing: Vec<&str> = [
        "# 改善の依頼（improvement request）",
        "### 1. `#/properties/title`",
        "#### いまの rule: `title-short`",
        "#### Concrete を Abstract の rule で判定した violated（1 件）",
        "#### 従う文書の unverified（1 件）",
        "  - いまの値: `\"会議\"`",
        "つまずいたのが x-prompt でなく、文書の値の側だと見きわめた位置は、Concrete を直さない。",
    ]
    .into_iter()
    .filter(|part| !text.contains(part))
    .collect();
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn 改善の依頼は_集めた判定が無い種類の節と_集めなかった文書の節を出さない() {
    let text = improvement_text(&improvement(
        position(Vec::new(), vec![finding("memo.json", Some("1"), "理由")]),
        Vec::new(),
    ));
    assert_eq!(
        (
            text.contains("Concrete を Abstract の rule で判定した violated"),
            text.contains("## 集めなかった文書")
        ),
        (false, false)
    );
}

#[test]
fn 改善の依頼は_集めなかった文書の_path_と理由を並べる() {
    let text = improvement_text(&improvement(
        position(Vec::new(), vec![finding("memo.json", Some("1"), "理由")]),
        vec![SkippedText {
            path: "gone.json".to_owned(),
            why: "文書がいまは無い".to_owned(),
        }],
    ));
    assert!(text.contains("## 集めなかった文書\n"));
    assert!(text.contains("- `gone.json`: 文書がいまは無い"));
}

#[test]
fn 改善の依頼の判定の理由に記号があっても_見出しにならず_コード枠に収まる() {
    let text = improvement_text(&improvement(
        position(
            vec![finding(
                "schemas/memo.json",
                None,
                "理由\n# 乗っ取りの見出し\n```",
            )],
            Vec::new(),
        ),
        Vec::new(),
    ));
    assert!(
        !text.lines().any(|line| line == "# 乗っ取りの見出し"),
        "{text}"
    );
}
