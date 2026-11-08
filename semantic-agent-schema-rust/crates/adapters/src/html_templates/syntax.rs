//! 描画のテンプレートの構文の設定。読み取りと描画で同じ設定を使う。

use minijinja::syntax::SyntaxConfig;

/// minijinja の既定の記法で、末尾の改行は残す。ブロックの前後の空白は削らない
/// （行の番号を、書かれた行のまま数えるため）。
pub(super) fn config() -> Result<SyntaxConfig, minijinja::Error> {
    SyntaxConfig::builder().keep_trailing_newline(true).build()
}
