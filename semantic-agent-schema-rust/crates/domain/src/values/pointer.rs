use std::fmt;
use std::sync::Arc;

use crate::failure::{ErrorCode, Failure};

/// 値オブジェクト JSON Pointer（RFC 6901）。instance location を表す。
/// 空文字列（ルート）か、`/` で始まる参照トークンの並び。`~` の後は `0` か `1` だけ。
/// 内部は共有の文字列で、複製は参照を増やすだけである（組と対象が同じ位置を大量に持つため）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pointer(Arc<str>);

impl Pointer {
    /// 形が違えば `pointer_malformed` の Failure を返す。
    pub fn new(value: &str) -> Result<Self, Failure> {
        if !is_pointer(value) {
            return Err(Failure::new(
                ErrorCode::PointerMalformed,
                "",
                format!("{value} は JSON Pointer の形でない"),
                "空文字列か、/ で始まり ~ の後が 0 か 1 の JSON Pointer を指定し直す",
            ));
        }
        Ok(Self(Arc::from(value)))
    }

    /// 参照トークンの並びから作る。`~` は `~0`、`/` は `~1` にエスケープする。
    pub fn from_tokens<'a>(tokens: impl IntoIterator<Item = &'a str>) -> Self {
        let mut value = String::new();
        for token in tokens {
            value.push('/');
            value.push_str(&token.replace('~', "~0").replace('/', "~1"));
        }
        Self(Arc::from(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_pointer(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let Some(rest) = value.strip_prefix('/') else {
        return false;
    };
    rest.split('/').all(|token| {
        let mut chars = token.chars();
        while let Some(c) = chars.next() {
            if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
                return false;
            }
        }
        true
    })
}

impl fmt::Display for Pointer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 形の表() {
        let cases: [(&str, bool); 9] = [
            ("", true),
            ("/", true),
            ("/a/b", true),
            ("/a~0b/c~1d", true),
            ("/a//b", true),
            ("a", false),
            ("/a~", false),
            ("/a~2", false),
            ("~0", false),
        ];
        for (input, accepted) in cases {
            assert_eq!(Pointer::new(input).is_ok(), accepted, "入力 {input:?}");
        }
    }

    #[test]
    fn トークンから作るとエスケープされ_形も満たす() {
        let pointer = Pointer::from_tokens(["a/b", "c~d"]);
        assert_eq!(pointer.as_str(), "/a~1b/c~0d");
        assert!(Pointer::new(pointer.as_str()).is_ok());
        assert_eq!(Pointer::from_tokens([]).as_str(), "");
    }
}
