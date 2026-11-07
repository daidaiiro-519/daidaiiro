use std::error::Error;
use std::fmt;

/// 失敗の種類。値は published-language/error-codes.json の code と同じ（試験が一致を確かめる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// コマンド行の引数が、引数のスキーマ（arguments）に違反している。
    ArgumentsInvalid,
    /// --json ・ --patch ・ --judgments ・ --matches に渡した文字列が、JSON として読めない。
    InvalidJson,
    /// path が working tree の外を指している（先頭の / ・ 空の要素 ・ . ・ .. ・ バックスラッシュ ・ コロン ・ NUL を含む）。
    PathOutside,
    /// コマンドを実行した場所が Git の working tree の中にない。
    NotInGit,
    /// path の JSON ドキュメントまたは入力のファイルが無い。
    FileNotFound,
    /// 作成しようとした path に、すでにファイルが在る。
    FileExists,
    /// ハッシュの文字列が、sha256: に16進64文字を続けた形になっていない。
    HashMalformed,
    /// 渡されたハッシュが、いまの内容のハッシュと違う（prompt を受け取ったあとに、ドキュメントが変わった）。
    HashMismatch,
    /// JSON Pointer の文字列が、RFC 6901 の形になっていない。
    PointerMalformed,
    /// ドキュメントの $schema が指す Concrete が、--schemas のディレクトリに無い。
    SchemaNotFound,
    /// 同じ $id の Concrete が、--schemas のディレクトリに2つ以上在る。
    SchemaDuplicate,
    /// ドキュメントが、従う Concrete のスキーマに違反している。
    SchemaViolation,
    /// Concrete が、Abstract の決まり（$ref の形 ・ x-prompt を書く所 ・ 使えないキーワード）に違反している。
    ConventionViolation,
    /// JSON Patch を、いまのドキュメントに当てられない（path が無い ・ test が合わない など）。
    PatchNotApplicable,
    /// AI が返した response（judgments または matches）が、prompt の求めと合わない（組の過不足 ・ prompt に無い path や instance location）。
    ResponseMismatch,
    /// デザインシステムのテンプレートが、読み込めない ・ 描画できない（記法の誤り ・ 渡していない値の参照 ・ ファイルが無い）。
    TemplateInvalid,
    /// デザイントークンの別名が、先が無い ・ 輪になっている ・ 型が合わない。
    TokenAliasInvalid,
    /// 文字と地の色の組の比が、4.5:1 に満たない。
    ContrastInsufficient,
    /// --operation で指した操作が、記録に無い。
    OperationNotFound,
    /// 操作の記録を開けない ・ 読めない。
    RecordUnavailable,
    /// 操作の記録が、別のコマンドに使われていて書けない。
    RecordLocked,
    /// 前の書き込みが、意図の行だけ書いて確定の行を書かないまま止まっている。
    WriteUnconfirmed,
    /// 読もうとした内容が大きく、メモリの上限に収まらない。
    MemoryLimitExceeded,
}

impl ErrorCode {
    /// 全値。
    pub const ALL: [ErrorCode; 23] = [
        ErrorCode::ArgumentsInvalid,
        ErrorCode::InvalidJson,
        ErrorCode::PathOutside,
        ErrorCode::NotInGit,
        ErrorCode::FileNotFound,
        ErrorCode::FileExists,
        ErrorCode::HashMalformed,
        ErrorCode::HashMismatch,
        ErrorCode::PointerMalformed,
        ErrorCode::SchemaNotFound,
        ErrorCode::SchemaDuplicate,
        ErrorCode::SchemaViolation,
        ErrorCode::ConventionViolation,
        ErrorCode::PatchNotApplicable,
        ErrorCode::ResponseMismatch,
        ErrorCode::TemplateInvalid,
        ErrorCode::TokenAliasInvalid,
        ErrorCode::ContrastInsufficient,
        ErrorCode::OperationNotFound,
        ErrorCode::RecordUnavailable,
        ErrorCode::RecordLocked,
        ErrorCode::WriteUnconfirmed,
        ErrorCode::MemoryLimitExceeded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::ArgumentsInvalid => "arguments_invalid",
            ErrorCode::InvalidJson => "invalid_json",
            ErrorCode::PathOutside => "path_outside",
            ErrorCode::NotInGit => "not_in_git",
            ErrorCode::FileNotFound => "file_not_found",
            ErrorCode::FileExists => "file_exists",
            ErrorCode::HashMalformed => "hash_malformed",
            ErrorCode::HashMismatch => "hash_mismatch",
            ErrorCode::PointerMalformed => "pointer_malformed",
            ErrorCode::SchemaNotFound => "schema_not_found",
            ErrorCode::SchemaDuplicate => "schema_duplicate",
            ErrorCode::SchemaViolation => "schema_violation",
            ErrorCode::ConventionViolation => "convention_violation",
            ErrorCode::PatchNotApplicable => "patch_not_applicable",
            ErrorCode::ResponseMismatch => "response_mismatch",
            ErrorCode::TemplateInvalid => "template_invalid",
            ErrorCode::TokenAliasInvalid => "token_alias_invalid",
            ErrorCode::ContrastInsufficient => "contrast_insufficient",
            ErrorCode::OperationNotFound => "operation_not_found",
            ErrorCode::RecordUnavailable => "record_unavailable",
            ErrorCode::RecordLocked => "record_locked",
            ErrorCode::WriteUnconfirmed => "write_unconfirmed",
            ErrorCode::MemoryLimitExceeded => "memory_limit_exceeded",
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
