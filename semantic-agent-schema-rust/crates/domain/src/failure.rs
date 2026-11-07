use std::error::Error;
use std::fmt;

/// error の種類の決まった名前。`as_str` の値は error-codes.json の code と同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    ArgumentsInvalid,
    SchemaNotFound,
    SchemaDuplicate,
    SchemaViolation,
    InvalidJson,
    ConventionViolation,
    PathOutside,
    FileExists,
    HashMismatch,
    PatchNotApplicable,
    RangeRequired,
    RangeViolation,
    ResponseMismatch,
    OperationNotFound,
    TemplateMissing,
    TemplateInvalid,
    TemplateReferenceMissing,
    TokenAliasInvalid,
    LightDarkMismatch,
    ContrastInsufficient,
    OutOverlap,
    FileNotFound,
    NotInGit,
    LogUnavailable,
    LogLocked,
}

impl ErrorCode {
    /// すべての code。
    pub const ALL: [ErrorCode; 25] = [
        ErrorCode::ArgumentsInvalid,
        ErrorCode::SchemaNotFound,
        ErrorCode::SchemaDuplicate,
        ErrorCode::SchemaViolation,
        ErrorCode::InvalidJson,
        ErrorCode::ConventionViolation,
        ErrorCode::PathOutside,
        ErrorCode::FileExists,
        ErrorCode::HashMismatch,
        ErrorCode::PatchNotApplicable,
        ErrorCode::RangeRequired,
        ErrorCode::RangeViolation,
        ErrorCode::ResponseMismatch,
        ErrorCode::OperationNotFound,
        ErrorCode::TemplateMissing,
        ErrorCode::TemplateInvalid,
        ErrorCode::TemplateReferenceMissing,
        ErrorCode::TokenAliasInvalid,
        ErrorCode::LightDarkMismatch,
        ErrorCode::ContrastInsufficient,
        ErrorCode::OutOverlap,
        ErrorCode::FileNotFound,
        ErrorCode::NotInGit,
        ErrorCode::LogUnavailable,
        ErrorCode::LogLocked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::ArgumentsInvalid => "arguments_invalid",
            ErrorCode::SchemaNotFound => "schema_not_found",
            ErrorCode::SchemaDuplicate => "schema_duplicate",
            ErrorCode::SchemaViolation => "schema_violation",
            ErrorCode::InvalidJson => "invalid_json",
            ErrorCode::ConventionViolation => "convention_violation",
            ErrorCode::PathOutside => "path_outside",
            ErrorCode::FileExists => "file_exists",
            ErrorCode::HashMismatch => "hash_mismatch",
            ErrorCode::PatchNotApplicable => "patch_not_applicable",
            ErrorCode::RangeRequired => "range_required",
            ErrorCode::RangeViolation => "range_violation",
            ErrorCode::ResponseMismatch => "response_mismatch",
            ErrorCode::OperationNotFound => "operation_not_found",
            ErrorCode::TemplateMissing => "template_missing",
            ErrorCode::TemplateInvalid => "template_invalid",
            ErrorCode::TemplateReferenceMissing => "template_reference_missing",
            ErrorCode::TokenAliasInvalid => "token_alias_invalid",
            ErrorCode::LightDarkMismatch => "light_dark_mismatch",
            ErrorCode::ContrastInsufficient => "contrast_insufficient",
            ErrorCode::OutOverlap => "out_overlap",
            ErrorCode::FileNotFound => "file_not_found",
            ErrorCode::NotInGit => "not_in_git",
            ErrorCode::LogUnavailable => "log_unavailable",
            ErrorCode::LogLocked => "log_locked",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// error のログイベントになる違反。code と、違反した path ・ 文面を持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    code: ErrorCode,
    path: String,
    message: String,
}

impl Failure {
    pub fn new(code: ErrorCode, path: &str, message: String) -> Self {
        Self {
            code,
            path: path.to_owned(),
            message,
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
        );
        assert_eq!(failure.to_string(), "hash_mismatch: 内容が変わった");
        assert_is_error(&failure);
    }
}
