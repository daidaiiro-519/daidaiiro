//! 明暗の名前のそろいと、文字と地の比（WCAG 2.2 の達成基準 1.4.3、通常の文字の 4.5:1）の検査。

use semantic_agent_schema_domain::{ErrorCode, Failure, Pointer};
use serde_json::Value;

/// 文字と地の比の下限。
pub(super) const MIN_CONTRAST: f64 = 4.5;

/// デザインシステムの contrast の 1 組。文字の色と地の色を、color.light ・ color.dark の下のトークンの名前で持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pair {
    pub text: String,
    pub background: String,
    pub usage: String,
}

/// 1 つの組の、明か暗での比と合否。
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Mode {
    pub ratio: f64,
    pub pass: bool,
    pub text_css: String,
    pub background_css: String,
}

/// 1 つの組の、明と暗の結果。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PairResult {
    pub pair: Pair,
    pub light: Mode,
    pub dark: Mode,
}

/// デザインシステムの contrast の組。無ければ空。形は design-system のスキーマが決めている。
pub(super) fn pairs_of(design_system: &Value) -> Vec<Pair> {
    let text = |item: &Value, key: &str| item[key].as_str().unwrap_or_default().to_owned();
    design_system["contrast"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| Pair {
            text: text(item, "text"),
            background: text(item, "background"),
            usage: text(item, "use"),
        })
        .collect()
}

fn group<'a>(tree: &'a Value, names: &[&str]) -> Option<&'a serde_json::Map<String, Value>> {
    names
        .iter()
        .try_fold(tree, |node, name| node.get(*name))?
        .as_object()
}

/// グループの下のトークンの名前（`a.b` の形）を、名前の順で返す。トークンは css を持つオブジェクト。
fn leaf_names(node: &serde_json::Map<String, Value>, prefix: &str, names: &mut Vec<String>) {
    for (key, child) in node {
        let Some(object) = child.as_object() else {
            continue;
        };
        match object.contains_key("css") {
            true => names.push(format!("{prefix}{key}")),
            false => leaf_names(object, &format!("{prefix}{key}."), names),
        }
    }
}

fn names_in(node: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut names = Vec::new();
    leaf_names(node, "", &mut names);
    names.sort();
    names
}

/// color.light と color.dark の両方が在るとき、トークンの名前が過不足なく同じかを確かめる。
/// 違えば `light_dark_mismatch`。片方しか無ければ、明暗の切り替えが無いので通す。
/// `file` は、失敗の文面に入れるデザイントークンのファイルの path。
pub(super) fn check_light_dark(tokens: &Value, file: &str) -> Result<(), Failure> {
    let (Some(light), Some(dark)) = (
        group(tokens, &["color", "light"]),
        group(tokens, &["color", "dark"]),
    ) else {
        return Ok(());
    };
    let (light, dark) = (names_in(light), names_in(dark));
    let only_light: Vec<&str> = light
        .iter()
        .filter(|name| !dark.contains(name))
        .map(String::as_str)
        .collect();
    let only_dark: Vec<&str> = dark
        .iter()
        .filter(|name| !light.contains(name))
        .map(String::as_str)
        .collect();
    let parts: Vec<String> = [
        ("color.dark に無い名前", only_light),
        ("color.light に無い名前", only_dark),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(label, names)| format!("{label}：{}", names.join(" ・ ")))
    .collect();
    if parts.is_empty() {
        return Ok(());
    }
    Err(Failure::new(
        ErrorCode::LightDarkMismatch,
        file,
        format!("{file} の /color：{}", parts.join("。")),
        "",
    )
    .with_instance_location(Pointer::from_tokens(["color"])))
}

/// sRGB の成分（0〜1）と alpha。css は、テンプレートに渡す CSS の文字列。
struct Rgb {
    r: f64,
    g: f64,
    b: f64,
    alpha: f64,
    css: String,
}

/// color.<mode> の下の名前の色を、sRGB で返す。比を計算できる色空間は srgb だけ。
fn color_of(tokens: &Value, mode: &str, name: &str) -> Result<Rgb, String> {
    let missing = || format!("{name} は color.{mode} に無い");
    let node = ["color", mode]
        .into_iter()
        .chain(name.split('.'))
        .try_fold(tokens, |node, step| node.get(step))
        .ok_or_else(missing)?;
    let object = node
        .as_object()
        .filter(|object| object.contains_key("colorSpace"))
        .ok_or_else(|| format!("color.{mode}.{name} は色のトークンでない"))?;
    let space = object["colorSpace"].as_str().unwrap_or_default();
    if space != "srgb" {
        return Err(format!(
            "color.{mode}.{name} の色空間 {space} は、比を計算できない（srgb だけ）"
        ));
    }
    let components = object["components"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    // none（文字列）は 0
    let component = |i: usize| components.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(Rgb {
        r: component(0),
        g: component(1),
        b: component(2),
        alpha: object.get("alpha").and_then(Value::as_f64).unwrap_or(1.0),
        css: object["css"].as_str().unwrap_or_default().to_owned(),
    })
}

/// WCAG 2.2 の relative luminance。sRGB の成分を線形にして 0.2126 R + 0.7152 G + 0.0722 B。
pub(super) fn luminance(r: f64, g: f64, b: f64) -> f64 {
    fn linear(v: f64) -> f64 {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG 2.2 の contrast ratio。(明るい方の L + 0.05) / (暗い方の L + 0.05)。
pub(super) fn contrast_ratio(a: f64, b: f64) -> f64 {
    let (lighter, darker) = if a < b { (b, a) } else { (a, b) };
    (lighter + 0.05) / (darker + 0.05)
}

fn mode_of(tokens: &Value, mode: &str, pair: &Pair) -> Result<Mode, String> {
    let text = color_of(tokens, mode, &pair.text)?;
    let background = color_of(tokens, mode, &pair.background)?;
    if background.alpha < 1.0 {
        return Err(format!(
            "{} は透明を含む色で、地として比を計算できない",
            pair.background
        ));
    }
    // 文字の透明は、地の上に重ねた色で比べる
    let over = |t: f64, b: f64| t * text.alpha + b * (1.0 - text.alpha);
    let ratio = contrast_ratio(
        luminance(
            over(text.r, background.r),
            over(text.g, background.g),
            over(text.b, background.b),
        ),
        luminance(background.r, background.g, background.b),
    );
    Ok(Mode {
        ratio,
        pass: ratio >= MIN_CONTRAST,
        text_css: text.css,
        background_css: background.css,
    })
}

/// 比を小数第 1 位で表す。切り捨てるので、4.5 に満たない比が 4.5 に見えない。
pub(super) fn format_ratio(ratio: f64) -> String {
    format!("{:.1}", (ratio * 10.0).floor() / 10.0)
}

/// 1 つの組の、明か暗での結果と、落ちたときの失敗。
fn judge(
    tokens: &Value,
    mode: &str,
    pair: &Pair,
    location: &Pointer,
    file: &str,
) -> (Mode, Option<Failure>) {
    match mode_of(tokens, mode, pair) {
        Ok(result) if result.pass => (result, None),
        Ok(result) => {
            let failure = Failure::new(
                ErrorCode::ContrastInsufficient,
                file,
                format!(
                    "{file} の {location}：{} と {} の比が {mode} で {}:1（4.5:1 未満）",
                    pair.text,
                    pair.background,
                    format_ratio(result.ratio)
                ),
                "",
            )
            .with_instance_location(location.clone());
            (result, Some(failure))
        }
        Err(message) => {
            let failure = Failure::new(
                ErrorCode::SchemaViolation,
                file,
                format!("{file} の {location}：{message}"),
                &format!(
                    "{file} の {location} の text と background を、color.light と color.dark に在る srgb の色のトークンの名前に直す"
                ),
            )
            .with_instance_location(location.clone());
            (Mode::default(), Some(failure))
        }
    }
}

/// contrast の組ごとに、明と暗の両方で文字と地の比を計算し、4.5:1 に満たなければ `contrast_insufficient`。
/// 組の名前が color.light か color.dark に無い ・ 比を計算できない色は `schema_violation`。
/// 結果は、違反があっても組の並びで返す。`file` は、デザインシステムのファイルの path。
pub(super) fn check_contrast(
    tokens: &Value,
    pairs: &[Pair],
    file: &str,
) -> (Vec<PairResult>, Vec<Failure>) {
    let judged: Vec<(PairResult, Vec<Failure>)> = pairs
        .iter()
        .enumerate()
        .map(|(index, pair)| {
            let location = Pointer::from_tokens(["contrast", index.to_string().as_str()]);
            let (light, light_failure) = judge(tokens, "light", pair, &location, file);
            let (dark, dark_failure) = judge(tokens, "dark", pair, &location, file);
            let result = PairResult {
                pair: pair.clone(),
                light,
                dark,
            };
            (
                result,
                light_failure.into_iter().chain(dark_failure).collect(),
            )
        })
        .collect();
    let failures = judged.iter().flat_map(|(_, f)| f.clone()).collect();
    let results = judged.into_iter().map(|(result, _)| result).collect();
    (results, failures)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn color(hex_components: [f64; 3]) -> Value {
        json!({"colorSpace": "srgb", "components": hex_components, "css": "x"})
    }

    fn tokens(light: [(&str, Value); 2], dark: [(&str, Value); 2]) -> Value {
        let group = |entries: [(&str, Value); 2]| {
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            )
        };
        json!({"color": {"light": group(light), "dark": group(dark)}})
    }

    fn pair() -> Pair {
        Pair {
            text: "ink".to_owned(),
            background: "bg".to_owned(),
            usage: "本文".to_owned(),
        }
    }

    fn codes(failures: &[Failure]) -> Vec<ErrorCode> {
        failures.iter().map(Failure::code).collect()
    }

    #[test]
    fn 黒と白の比は_21対1() {
        let ratio = contrast_ratio(luminance(0.0, 0.0, 0.0), luminance(1.0, 1.0, 1.0));
        assert!((ratio - 21.0).abs() < 1e-9, "{ratio}");
    }

    #[test]
    fn 同じ色の比は_1対1() {
        let l = luminance(0.5, 0.5, 0.5);
        assert!((contrast_ratio(l, l) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn 比は引数の順に依らない() {
        let (a, b) = (luminance(0.1, 0.2, 0.3), luminance(0.9, 0.8, 0.7));
        assert!((contrast_ratio(a, b) - contrast_ratio(b, a)).abs() < 1e-12);
    }

    #[test]
    fn 白地の_767676_の比は_4_54_で通る_境界の上() {
        // #767676 は、白の上で 4.5:1 を超える最も明るい灰色（4.54:1）
        let c = 118.0 / 255.0;
        let t = tokens(
            [("ink", color([c, c, c])), ("bg", color([1.0, 1.0, 1.0]))],
            [
                ("ink", color([1.0, 1.0, 1.0])),
                ("bg", color([0.0, 0.0, 0.0])),
            ],
        );
        let (results, failures) = check_contrast(&t, &[pair()], "d.json");
        assert_eq!(
            (
                failures.len(),
                results[0].light.pass,
                format_ratio(results[0].light.ratio)
            ),
            (0, true, "4.5".to_owned())
        );
    }

    #[test]
    fn 白地の_777777_の比は_4_48_で落ちる_境界の下() {
        // #777777 は白の上で 4.48:1。4.5 に丸めても通さない
        let c = 119.0 / 255.0;
        let t = tokens(
            [("ink", color([c, c, c])), ("bg", color([1.0, 1.0, 1.0]))],
            [
                ("ink", color([1.0, 1.0, 1.0])),
                ("bg", color([0.0, 0.0, 0.0])),
            ],
        );
        let (results, failures) = check_contrast(&t, &[pair()], "d.json");
        assert_eq!(
            (
                codes(&failures),
                results[0].light.pass,
                format_ratio(results[0].light.ratio)
            ),
            (
                vec![ErrorCode::ContrastInsufficient],
                false,
                "4.4".to_owned()
            )
        );
    }

    #[test]
    fn 暗だけが足りなくても_その組は落ちる() {
        let t = tokens(
            [
                ("ink", color([0.0, 0.0, 0.0])),
                ("bg", color([1.0, 1.0, 1.0])),
            ],
            [
                ("ink", color([0.3, 0.3, 0.3])),
                ("bg", color([0.0, 0.0, 0.0])),
            ],
        );
        let (results, failures) = check_contrast(&t, &[pair()], "d.json");
        assert_eq!(
            (
                codes(&failures),
                results[0].light.pass,
                results[0].dark.pass
            ),
            (vec![ErrorCode::ContrastInsufficient], true, false)
        );
    }

    #[test]
    fn 組の名前が無ければ_schema_violation() {
        let t = tokens(
            [
                ("ink", color([0.0, 0.0, 0.0])),
                ("bg", color([1.0, 1.0, 1.0])),
            ],
            [
                ("ink", color([1.0, 1.0, 1.0])),
                ("bg", color([0.0, 0.0, 0.0])),
            ],
        );
        let missing = Pair {
            text: "nothing".to_owned(),
            ..pair()
        };
        let (_, failures) = check_contrast(&t, &[missing], "d.json");
        assert_eq!(
            codes(&failures),
            vec![ErrorCode::SchemaViolation, ErrorCode::SchemaViolation]
        );
    }

    #[test]
    fn 文字の透明は地に重ねた色で比べる() {
        let faint =
            json!({"colorSpace": "srgb", "components": [0, 0, 0], "alpha": 0.1, "css": "x"});
        let t = tokens(
            [("ink", faint.clone()), ("bg", color([1.0, 1.0, 1.0]))],
            [("ink", faint), ("bg", color([1.0, 1.0, 1.0]))],
        );
        let (_, failures) = check_contrast(&t, &[pair()], "d.json");
        assert_eq!(
            codes(&failures),
            vec![
                ErrorCode::ContrastInsufficient,
                ErrorCode::ContrastInsufficient
            ]
        );
    }

    #[test]
    fn 明暗の名前がそろっていれば通り_ずれていれば_light_dark_mismatch() {
        let same = tokens(
            [("ink", color([0.0; 3])), ("bg", color([1.0; 3]))],
            [("ink", color([1.0; 3])), ("bg", color([0.0; 3]))],
        );
        let skewed = tokens(
            [("ink", color([0.0; 3])), ("line", color([1.0; 3]))],
            [("ink", color([1.0; 3])), ("bg", color([0.0; 3]))],
        );
        assert_eq!(
            (
                check_light_dark(&same, "t.json").is_ok(),
                check_light_dark(&skewed, "t.json").map_err(|f| f.code()),
            ),
            (true, Err(ErrorCode::LightDarkMismatch))
        );
    }

    #[test]
    fn 片方しか無ければ_明暗の切り替えが無いので通す() {
        let only_light = json!({"color": {"light": {"ink": color([0.0; 3])}}});
        assert!(check_light_dark(&only_light, "t.json").is_ok());
    }

    #[test]
    fn 比の表示は切り捨てで_4_5_に満たない比を_4_5_と見せない() {
        assert_eq!(
            (format_ratio(4.4999), format_ratio(4.5), format_ratio(21.0)),
            ("4.4".to_owned(), "4.5".to_owned(), "21.0".to_owned())
        );
    }
}
