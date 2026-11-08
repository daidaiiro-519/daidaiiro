//! 平らにしたテンプレートの文字列から、`<script>` と `<style>` の要素を見つける。
//! HTML の要素の中身（raw text）は、次の `</script` か `</style` までである。

use std::ops::Range;

/// 要素の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Script,
    Style,
}

/// `<script>` か `<style>` の要素 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Element {
    pub kind: Kind,
    /// 開始タグの、要素の名前の後ろから `>` の手前まで（属性の並び）。
    tag: String,
    /// 中身の、文字列の中の範囲。
    pub body: Range<usize>,
}

impl Element {
    /// 属性の値。名前は大文字小文字を区別しない。値の無い属性は空文字列。
    pub fn attribute(&self, name: &str) -> Option<String> {
        attributes(&self.tag)
            .into_iter()
            .find(|(attribute, _)| attribute.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }

    /// 中身が JS か。type が無い ・ 空 ・ `module` ・ JS の MIME type（`javascript` か `ecmascript` を含む）のとき。
    pub fn is_javascript(&self) -> bool {
        if self.kind != Kind::Script {
            return false;
        }
        match self.attribute("type") {
            None => true,
            Some(kind) => {
                let kind = kind.trim().to_ascii_lowercase();
                kind.is_empty()
                    || kind == "module"
                    || kind.contains("javascript")
                    || kind.contains("ecmascript")
            }
        }
    }

    /// ES モジュールか。
    pub fn is_module(&self) -> bool {
        self.attribute("type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("module"))
    }
}

/// 属性の並びを、名前と値の組にする。値は、引用符で囲んでも囲まなくてもよい。
fn attributes(tag: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = tag.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' && chars[i] != '/' {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            match chars.get(i) {
                Some(&quote @ ('"' | '\'')) => {
                    i += 1;
                    while i < chars.len() && chars[i] != quote {
                        value.push(chars[i]);
                        i += 1;
                    }
                    i += 1;
                }
                _ => {
                    while i < chars.len() && !chars[i].is_whitespace() {
                        value.push(chars[i]);
                        i += 1;
                    }
                }
            }
        }
        if !name.is_empty() {
            found.push((name, value));
        }
    }
    found
}

/// 開始タグの `>` の位置。引用符の中の `>` は数えない。
fn tag_end(text: &str, from: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (offset, c) in text[from..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(from + offset),
            (None, _) => {}
        }
    }
    None
}

/// `<script>` と `<style>` の要素を、書かれた順で返す。
pub(super) fn scan(text: &str) -> Vec<Element> {
    // 小文字にしても、ASCII だけなので位置は変わらない
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(relative) = lower[at..].find('<') {
        let open = at + relative;
        let kind = [("<script", Kind::Script), ("<style", Kind::Style)]
            .into_iter()
            .find(|(name, _)| {
                lower[open..].starts_with(name)
                    && lower[open + name.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_whitespace() || c == '>' || c == '/')
            });
        let Some((name, kind)) = kind else {
            at = open + 1;
            continue;
        };
        let Some(end) = tag_end(text, open + name.len()) else {
            break;
        };
        let body_start = end + 1;
        let close = match kind {
            Kind::Script => "</script",
            Kind::Style => "</style",
        };
        let body_end = lower[body_start..]
            .find(close)
            .map_or(text.len(), |i| body_start + i);
        found.push(Element {
            kind,
            tag: text[open + name.len()..end].to_owned(),
            body: body_start..body_end,
        });
        at = body_end;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(text: &str) -> Vec<(Kind, &str)> {
        scan(text)
            .into_iter()
            .map(|e| (e.kind, &text[e.body]))
            .collect()
    }

    #[test]
    fn script_と_style_の中身を_書かれた順で返す() {
        let text = "<p>x</p><style>a{}</style><SCRIPT>b()</SCRIPT>";
        assert_eq!(
            bodies(text),
            vec![(Kind::Style, "a{}"), (Kind::Script, "b()")]
        );
    }

    #[test]
    fn 名前が前方一致するだけの要素は_読まない() {
        assert_eq!(bodies("<scripts>x</scripts><styled>y</styled>"), vec![]);
    }

    #[test]
    fn type_が無い_空_module_javascript_の_script_は_js() {
        let kinds: Vec<bool> = [
            "<script>",
            "<script type=\"\">",
            "<script type=module>",
            "<script type=\"text/javascript\">",
            "<script type=\"application/json\">",
            "<script type=\"text/template\">",
        ]
        .into_iter()
        .map(|tag| scan(&format!("{tag}x</script>"))[0].is_javascript())
        .collect();
        assert_eq!(kinds, vec![true, true, true, true, false, false]);
    }

    #[test]
    fn 属性は_引用符の有無に依らず_名前で引ける() {
        let element = &scan("<script type='application/json' ID=doc data-type=\"x\">1</script>")[0];
        assert_eq!(
            (
                element.attribute("id"),
                element.attribute("type"),
                element.attribute("src")
            ),
            (
                Some("doc".to_owned()),
                Some("application/json".to_owned()),
                None
            )
        );
    }

    #[test]
    fn 閉じタグが無い要素は_末尾までが中身() {
        assert_eq!(bodies("<script>a()"), vec![(Kind::Script, "a()")]);
    }

    #[test]
    fn 開始タグの属性の中の_大なり記号では_タグは終わらない() {
        assert_eq!(
            bodies("<script data-x=\"a>b\">c()</script>"),
            vec![(Kind::Script, "c()")]
        );
    }
}
