use std::fmt;

use crate::failure::{ErrorCode, Failure};

/// 値オブジェクト Path。working tree の top-level directory からの相対のパス。
/// 絶対パス ・ 空 ・ 空の要素 ・ `.` ・ `..` の要素を持つ値は作れない（外を指さない）。
/// シンボリックリンクの先は、ファイルシステムを見る adapters が確かめる。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Path(String);

impl Path {
    /// 外を指す形なら `path_outside` の Failure を返す。
    pub fn new(value: &str) -> Result<Self, Failure> {
        let outside = value
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..");
        if outside {
            return Err(Failure::new(
                ErrorCode::PathOutside,
                value,
                format!("{value} は working tree の外を指す"),
            ));
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 外を指す形は拒否し_中の形は受け入れる() {
        let cases: [(&str, bool); 14] = [
            ("a.json", true),
            ("dir/a.json", true),
            ("dir/sub/a.json", true),
            (".hidden/a.json", true),
            ("a..b/c", true),
            ("", false),
            ("/", false),
            ("/etc/passwd", false),
            ("dir//a.json", false),
            ("dir/", false),
            (".", false),
            ("..", false),
            ("dir/./a.json", false),
            ("dir/../a.json", false),
        ];
        for (input, accepted) in cases {
            let result = Path::new(input);
            assert_eq!(result.is_ok(), accepted, "入力 {input:?}");
            if let Err(failure) = result {
                assert_eq!(failure.code(), ErrorCode::PathOutside);
                assert_eq!(failure.path(), input);
            }
        }
    }
}
