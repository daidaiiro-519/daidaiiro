use std::error::Error;
use std::fmt;

/// R1 の型が使う失敗の種類の決まった名前。公開された言葉の一覧は R2 で定義する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// path が working tree の外を指す。
    PathOutside,
    /// 期待するハッシュが現在のハッシュと違う。
    HashMismatch,
    /// ハッシュの文字列の形が違う。
    HashMalformed,
    /// JSON Pointer の文字列の形が違う。
    PointerMalformed,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::PathOutside => "path_outside",
            ErrorCode::HashMismatch => "hash_mismatch",
            ErrorCode::HashMalformed => "hash_malformed",
            ErrorCode::PointerMalformed => "pointer_malformed",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 違反。code と、違反した位置 ・ 文面 ・ AI が次にすることを持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    code: ErrorCode,
    path: String,
    message: String,
    next_action: String,
}

impl Failure {
    pub fn new(code: ErrorCode, path: &str, message: String, next_action: &str) -> Self {
        Self {
            code,
            path: path.to_owned(),
            message,
            next_action: next_action.to_owned(),
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }

    /// 違反した path。無ければ空。
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// AI が次にすること。
    pub fn next_action(&self) -> &str {
        &self.next_action
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl Error for Failure {}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_is_error<E: Error + Send + Sync + 'static>(_: &E) {}

    #[test]
    fn 文面は_code_と_message() {
        let failure = Failure::new(
            ErrorCode::HashMismatch,
            "a.json",
            "内容が変わった".to_owned(),
            "読み直して、新しいハッシュで再度置き換える",
        );
        assert_eq!(failure.to_string(), "hash_mismatch: 内容が変わった");
        assert_is_error(&failure);
    }

    #[test]
    fn すべての_code_で_位置_文面_次にすることが空でない() {
        for code in [
            ErrorCode::PathOutside,
            ErrorCode::HashMismatch,
            ErrorCode::HashMalformed,
            ErrorCode::PointerMalformed,
        ] {
            let failure = Failure::new(code, "a.json", "文面".to_owned(), "直す");
            assert_eq!(failure.code(), code);
            assert!(!failure.path().is_empty(), "{code}");
            assert!(!failure.message().is_empty(), "{code}");
            assert!(!failure.next_action().is_empty(), "{code}");
        }
    }
}
