//! 違反の文面。jsonschema の文面は使わず、既存のシナリオが使うキーワードは同じ文面を自分で作る。
//! 作らないキーワードは jsonschema の文面のままにする。

use serde_json::Value;

/// `keyword` の違反の文面。`instance` は違反した値、`rule` はスキーマの中の、そのキーワードの値。
pub(crate) fn describe(
    keyword: &str,
    fallback: &str,
    instance: Option<&Value>,
    rule: Option<&Value>,
) -> String {
    let described = match (keyword, instance, rule) {
        ("minLength" | "maxLength", Some(Value::String(text)), Some(want)) => Some(format!(
            "{keyword}: got {}, want {want}",
            text.chars().count()
        )),
        ("minimum" | "maximum", Some(got @ Value::Number(_)), Some(want)) => {
            Some(format!("{keyword}: got {got}, want {want}"))
        }
        ("required", Some(Value::Object(object)), Some(Value::Array(names))) => {
            missing_properties(object.keys().map(String::as_str), names)
        }
        ("falseSchema", _, _) => Some("value must be false".to_owned()),
        _ => None,
    };
    described.unwrap_or_else(|| fallback.to_owned())
}

fn missing_properties<'a>(
    present: impl Iterator<Item = &'a str>,
    names: &[Value],
) -> Option<String> {
    let present: Vec<&str> = present.collect();
    let missing: Vec<String> = names
        .iter()
        .filter_map(Value::as_str)
        .filter(|name| !present.contains(name))
        .map(|name| format!("'{name}'"))
        .collect();
    match missing.as_slice() {
        [] => None,
        [one] => Some(format!("missing property {one}")),
        many => Some(format!("missing properties {}", many.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn 文字数の下限は_got_と_want_を並べる() {
        let text = describe("minLength", "既定", Some(&json!("")), Some(&json!(1)));
        assert_eq!(text, "minLength: got 0, want 1");
    }

    #[test]
    fn 必須の欠けは_欠けた名前だけを書く() {
        let instance = json!({"a": 1});
        let one = describe(
            "required",
            "既定",
            Some(&instance),
            Some(&json!(["a", "b"])),
        );
        let many = describe(
            "required",
            "既定",
            Some(&instance),
            Some(&json!(["b", "c"])),
        );
        assert_eq!(one, "missing property 'b'");
        assert_eq!(many, "missing properties 'b', 'c'");
    }

    #[test]
    fn 作らないキーワードは_既定の文面のまま() {
        let text = describe(
            "pattern",
            "既定の文面",
            Some(&json!("x")),
            Some(&json!("^a")),
        );
        assert_eq!(text, "既定の文面");
    }
}
