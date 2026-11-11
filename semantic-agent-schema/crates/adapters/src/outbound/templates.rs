//! テンプレートの描画（minijinja）。prompt の text を作る。描画（render）も、同じ処理系を使うために、ここに 1 つだけ置く。
//!
//! 製品に組み込みのテンプレートは `templates/` に置き、`include_str!` で実行ファイルへ埋め込む。
//! 差し込みの安全は、テンプレートの共通のマクロ（`templates/macros.md.j2`）が持つ。
//! 関数 ・ フィルターは足さず、minijinja の組み込みだけを使う。無い名前を引くと描画は失敗する。

use minijinja::syntax::SyntaxConfig;
use minijinja::value::Serde;
use minijinja::{AutoEscape, Environment, UndefinedBehavior};
use semantic_agent_schema_domain::{ErrorCode, Failure};
use serde::Serialize;

/// 組み込みのテンプレート（名前と中身）。
const BUILT_IN: [(&str, &str); 5] = [
    ("macros.md.j2", include_str!("../../templates/macros.md.j2")),
    (
        "prompt/generation_request.md.j2",
        include_str!("../../templates/prompt/generation_request.md.j2"),
    ),
    (
        "prompt/judgment_request.md.j2",
        include_str!("../../templates/prompt/judgment_request.md.j2"),
    ),
    (
        "prompt/update_request.md.j2",
        include_str!("../../templates/prompt/update_request.md.j2"),
    ),
    (
        "prompt/improvement_request.md.j2",
        include_str!("../../templates/prompt/improvement_request.md.j2"),
    ),
];

/// テンプレートの一式。
pub struct Templates {
    environment: Environment<'static>,
}

impl Templates {
    /// 組み込みのテンプレートを持つ一式。組み込みのテンプレートが読めなければ `template_invalid`。
    pub fn built_in() -> Result<Self, Failure> {
        let mut environment = Environment::new();
        // 出力は Markdown ・ 文字列で、HTML ではない。拡張子に依らず、自動のエスケープを掛けない。
        environment.set_auto_escape_callback(|_| AutoEscape::None);
        environment.set_undefined_behavior(UndefinedBehavior::Strict);
        let syntax = SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .map_err(|error| invalid("syntax", &error))?;
        environment.set_syntax(syntax);
        for (name, source) in BUILT_IN {
            // 改行は LF にそろえる。Windows で git が CRLF にして取り出しても、描画の結果を OS で変えないため
            environment
                .add_template_owned(name.to_string(), source.replace("\r\n", "\n"))
                .map_err(|error| invalid(name, &error))?;
        }
        Ok(Self { environment })
    }

    /// 名前のテンプレートに `context` を渡して描画する。
    pub fn render<C: Serialize>(&self, name: &str, context: &C) -> Result<String, Failure> {
        self.environment
            .get_template(name)
            .and_then(|template| template.render(Serde(context)))
            .map_err(|error| invalid(name, &error))
    }
}

fn invalid(name: &str, error: &minijinja::Error) -> Failure {
    Failure::new(
        ErrorCode::TemplateInvalid,
        name,
        format!("テンプレート {name} を描画できない（{error:#}）"),
        "テンプレートの記法と、渡す値の名前を直す",
    )
}
