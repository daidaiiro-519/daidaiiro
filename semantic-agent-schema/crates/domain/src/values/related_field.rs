use std::borrow::Cow;
use std::sync::Arc;

use crate::failure::{ErrorCode, Failure};
use crate::values::pointer::Pointer;

/// 値オブジェクト RelatedField。rule の判定に関わるほかの値の位置。2 つの書き方がある。
///
/// - ルートからの JSON Pointer（RFC 6901。例 `/start`）
/// - 相対 JSON Pointer（例 `1/start`）。先頭は、rule が当たる値の位置から上へ上がる段数（`0` か正の整数）で、
///   そのあとに JSON Pointer が続く（無くてもよい）。末尾が `#` のもの（参照先の名前を返す形）と、
///   添字の足し引き（`1+1`）は書けない。
///
/// 相対の位置は、rule が当たる値の位置（instance location）を与えて、ルートからの位置に解決する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedField {
    text: Arc<str>,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Absolute(Pointer),
    Relative { ups: usize, rest: Arc<str> },
}

impl RelatedField {
    /// 形が違えば `pointer_malformed` の Failure を返す。
    pub fn new(text: &str) -> Result<Self, Failure> {
        let digits = text.chars().take_while(char::is_ascii_digit).count();
        let kind = if digits == 0 {
            Kind::Absolute(Pointer::new(text)?)
        } else {
            let (head, rest) = text.split_at(digits);
            let ups = head
                .parse::<usize>()
                .ok()
                .filter(|_| head == "0" || !head.starts_with('0'))
                .ok_or_else(|| malformed(text))?;
            if text.ends_with('#') {
                return Err(malformed(text));
            }
            if !rest.is_empty() {
                Pointer::new(rest).map_err(|_| malformed(text))?;
            }
            Kind::Relative {
                ups,
                rest: Arc::from(rest),
            }
        };
        Ok(Self {
            text: Arc::from(text),
            kind,
        })
    }

    /// 書かれたままの文字列。
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// ルートからの位置に解決する。`location` は、rule が当たる値の位置。
    /// 相対の位置が、ルートより上へ出るときは `None`。
    pub fn resolve(&self, location: &Pointer) -> Option<Cow<'_, Pointer>> {
        match &self.kind {
            Kind::Absolute(pointer) => Some(Cow::Borrowed(pointer)),
            Kind::Relative { ups, rest } => {
                let mut base = location.as_str();
                for _ in 0..*ups {
                    base = &base[..base.rfind('/')?];
                }
                Pointer::new(&format!("{base}{rest}")).ok().map(Cow::Owned)
            }
        }
    }
}

fn malformed(text: &str) -> Failure {
    Failure::new(
        ErrorCode::PointerMalformed,
        "",
        format!("{text} は JSON Pointer でも相対 JSON Pointer でもない"),
        "/ で始まる JSON Pointer（例 /start）か、上へ上がる段数で始まる相対 JSON Pointer（例 1/start）を書く。末尾の # は書けない",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表の 1 行。書き方 ・ rule が当たる位置 ・ 解決した位置（解決できなければ None）。作れない書き方は別の表で見る。
    type Case = (&'static str, &'static str, Option<&'static str>);

    fn resolved(text: &str, location: &str) -> Option<String> {
        RelatedField::new(text)
            .unwrap()
            .resolve(&Pointer::new(location).unwrap())
            .map(|pointer| pointer.as_str().to_owned())
    }

    #[test]
    fn 解決の表() {
        let cases: [Case; 8] = [
            ("/start", "/items/0/end", Some("/start")),
            ("", "/items/0/end", Some("")),
            ("1/start", "/items/0/end", Some("/items/0/start")),
            ("2/title", "/items/0/end", Some("/items/title")),
            ("0/x", "/a", Some("/a/x")),
            ("1", "/a", Some("")),
            ("2/x", "/a", None),
            ("1/start", "", None),
        ];
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(text, location, expected)| resolved(text, location).as_deref() != *expected)
            .map(|(text, ..)| *text)
            .collect();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn 書き方の表() {
        let cases: [(&str, bool); 11] = [
            ("/start", true),
            ("", true),
            ("0", true),
            ("1/a~1b", true),
            ("12/start", true),
            ("1#", false),
            ("1/start#", false),
            ("1+1", false),
            ("01/start", false),
            ("start", false),
            ("1/a~2", false),
        ];
        let wrong: Vec<&str> = cases
            .iter()
            .filter(|(text, accepted)| RelatedField::new(text).is_ok() != *accepted)
            .map(|(text, _)| *text)
            .collect();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn 書かれたままの文字列を取り出せる() {
        assert_eq!(RelatedField::new("1/start").unwrap().as_str(), "1/start");
    }
}
