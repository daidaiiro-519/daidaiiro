//! 変更の確認（review）の枠の見た目。枠の色と文字の大きさは、使う側のデザインシステムから引く。
//!
//! 色は、contrast の最初の組（文字の色と、その文字を置く地の色）を明と暗の両方で使う。この組は、描画と同じ検査
//! （文字と地の比が 4.5:1 以上）を通っている。contrast が無いデザインシステムには、基盤の値（中立の灰色）を使う。
//! 文字の大きさは、名前に font を含む dimension のトークンの最初の 1 つ、書体は fontFamily のトークンの最初の 1 つ。
//! 無ければ基盤の値（1rem ・ system-ui）を使う。

use serde_json::{Value, json};

use super::CheckedTokens;
use super::tokens::css_of;

/// 文字と地の組の既定。明と暗の両方で 4.5:1 以上になる値。
const DEFAULT_LIGHT: (&str, &str) = ("#1f1f1f", "#ffffff");
const DEFAULT_DARK: (&str, &str) = ("#ececec", "#161616");
const DEFAULT_FONT_SIZE: &str = "1rem";
const DEFAULT_FONT_FAMILY: &str = "system-ui, sans-serif";

/// 枠の見た目を、テンプレートに渡す値にする。
pub(crate) fn frame_style(tokens: &CheckedTokens) -> Value {
    let (light, dark) = tokens.results.first().map_or_else(
        || {
            (
                (DEFAULT_LIGHT.0.to_owned(), DEFAULT_LIGHT.1.to_owned()),
                (DEFAULT_DARK.0.to_owned(), DEFAULT_DARK.1.to_owned()),
            )
        },
        |pair| {
            (
                (
                    pair.light.text_css.clone(),
                    pair.light.background_css.clone(),
                ),
                (pair.dark.text_css.clone(), pair.dark.background_css.clone()),
            )
        },
    );
    let in_order = |kind: &str, wanted: fn(&str) -> bool| {
        let mut found: Vec<&super::tokens::Token> = tokens
            .list
            .iter()
            .filter(|token| token.kind == kind && wanted(&token.name))
            .collect();
        found.sort_by_key(|token| {
            tokens
                .order
                .iter()
                .position(|name| *name == token.name)
                .unwrap_or(tokens.order.len())
        });
        found.first().map(|token| css_of(&token.kind, &token.value))
    };
    let font_size = in_order("dimension", |name| name.to_lowercase().contains("font"))
        .unwrap_or_else(|| DEFAULT_FONT_SIZE.to_owned());
    let font_family =
        in_order("fontFamily", |_| true).unwrap_or_else(|| DEFAULT_FONT_FAMILY.to_owned());
    json!({
        "light": {"text": light.0, "background": light.1},
        "dark": {"text": dark.0, "background": dark.1},
        "fontFamily": font_family,
        "fontSize": font_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::rendering::contrast::{
        MIN_CONTRAST, Mode, Pair, PairResult, contrast_ratio, luminance,
    };
    use crate::use_cases::rendering::tokens::Token;
    use semantic_agent_schema_domain::{Path, Pointer};

    fn hex(text: &str) -> f64 {
        let channel = |at: usize| {
            f64::from(u8::from_str_radix(&text[at..at + 2], 16).unwrap_or_default()) / 255.0
        };
        luminance(channel(1), channel(3), channel(5))
    }

    fn token(name: &str, kind: &str, value: Value) -> Token {
        Token {
            name: name.to_owned(),
            location: Pointer::new("/x").unwrap(),
            kind: kind.to_owned(),
            value,
            alias: false,
            inherited: false,
            description: String::new(),
        }
    }

    fn checked(list: Vec<Token>, results: Vec<PairResult>) -> CheckedTokens {
        let order = list.iter().map(|token| token.name.clone()).collect();
        CheckedTokens {
            path: Path::new("a.tokens.json").unwrap(),
            tree: Value::Null,
            list,
            order,
            results,
        }
    }

    fn mode(text: &str, background: &str) -> Mode {
        Mode {
            ratio: 7.0,
            pass: true,
            text_css: text.to_owned(),
            background_css: background.to_owned(),
        }
    }

    #[test]
    fn 既定の文字と地は_明暗の両方で基準を満たす() {
        let ratios = [DEFAULT_LIGHT, DEFAULT_DARK]
            .map(|(text, background)| contrast_ratio(hex(text), hex(background)));
        assert_eq!(ratios.map(|ratio| ratio >= MIN_CONTRAST), [true, true]);
    }

    #[test]
    fn contrast_が無ければ_既定の値() {
        let style = frame_style(&checked(Vec::new(), Vec::new()));
        assert_eq!(style["light"]["text"], json!("#1f1f1f"));
        assert_eq!(style["dark"]["background"], json!("#161616"));
        assert_eq!(style["fontSize"], json!("1rem"));
        assert_eq!(style["fontFamily"], json!("system-ui, sans-serif"));
    }

    #[test]
    fn 最初の組の色と_トークンの書体と大きさを使う() {
        let pair = PairResult {
            pair: Pair {
                text: "ink".to_owned(),
                background: "bg".to_owned(),
                usage: "本文".to_owned(),
            },
            light: mode("#111111", "#fafafa"),
            dark: mode("#eeeeee", "#101010"),
        };
        let tokens = checked(
            vec![
                token(
                    "space.small",
                    "dimension",
                    json!({"value": 4, "unit": "px"}),
                ),
                token(
                    "font.size.base",
                    "dimension",
                    json!({"value": 18, "unit": "px"}),
                ),
                token("font.family.body", "fontFamily", json!("Noto Sans JP")),
            ],
            vec![pair],
        );
        let style = frame_style(&tokens);
        assert_eq!(
            style["light"],
            json!({"text": "#111111", "background": "#fafafa"})
        );
        assert_eq!(
            style["dark"],
            json!({"text": "#eeeeee", "background": "#101010"})
        );
        assert_eq!(style["fontSize"], json!("18px"));
        assert_eq!(style["fontFamily"], json!("\"Noto Sans JP\""));
    }
}
