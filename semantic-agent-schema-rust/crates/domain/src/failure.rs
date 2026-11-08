use std::error::Error;
use std::fmt;

use crate::aggregates::validation::violation::Violation;
use crate::values::pointer::Pointer;

/// 失敗の種類。値は published-language/error-code.schema.json の列挙と同じ（試験が一致を確かめる）。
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
    /// デザインシステムのテンプレートが、描画できない（記法の誤り ・ `<script>` の JS の構文の誤り ・ `<script>` と `<style>` の中への値の差し込み ・ 描く途中の失敗）。
    TemplateInvalid,
    /// 描くインスタンスの Concrete の x-view に当たるテンプレートが、デザインシステムの templates に無い。
    TemplateMissing,
    /// テンプレートが読む名前が、渡していない名前である ・ Concrete にもデザイントークンにも無い欄である。
    TemplateReferenceMissing,
    /// デザイントークンの別名が、先が無い ・ 輪になっている ・ 型が合わない。
    TokenAliasInvalid,
    /// 文字と地の色の組の比が、4.5:1 に満たない。
    ContrastInsufficient,
    /// デザイントークンの color.light と color.dark で、トークンの名前がそろっていない。
    LightDarkMismatch,
    /// 書き出す先が、入力のファイルと重なる、または書き出す先どうしが重なる。
    OutOverlap,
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
    /// path のファイルが在るのに、読めない（権限がない ・ ディレクトリである ・ 入出力の失敗）。
    FileUnreadable,
    /// path のファイルを書けない（権限がない ・ 空き容量がない ・ 入出力の失敗）。
    FileUnwritable,
}

impl ErrorCode {
    /// 全値。
    pub const ALL: [ErrorCode; 29] = [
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
        ErrorCode::TemplateMissing,
        ErrorCode::TemplateReferenceMissing,
        ErrorCode::TokenAliasInvalid,
        ErrorCode::ContrastInsufficient,
        ErrorCode::LightDarkMismatch,
        ErrorCode::OutOverlap,
        ErrorCode::OperationNotFound,
        ErrorCode::RecordUnavailable,
        ErrorCode::RecordLocked,
        ErrorCode::WriteUnconfirmed,
        ErrorCode::MemoryLimitExceeded,
        ErrorCode::FileUnreadable,
        ErrorCode::FileUnwritable,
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
            ErrorCode::TemplateMissing => "template_missing",
            ErrorCode::TemplateReferenceMissing => "template_reference_missing",
            ErrorCode::TokenAliasInvalid => "token_alias_invalid",
            ErrorCode::ContrastInsufficient => "contrast_insufficient",
            ErrorCode::LightDarkMismatch => "light_dark_mismatch",
            ErrorCode::OutOverlap => "out_overlap",
            ErrorCode::OperationNotFound => "operation_not_found",
            ErrorCode::RecordUnavailable => "record_unavailable",
            ErrorCode::RecordLocked => "record_locked",
            ErrorCode::WriteUnconfirmed => "write_unconfirmed",
            ErrorCode::MemoryLimitExceeded => "memory_limit_exceeded",
            ErrorCode::FileUnreadable => "file_unreadable",
            ErrorCode::FileUnwritable => "file_unwritable",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 違反。code と、違反した位置 ・ 文面 ・ AI が次にすることを持つ。
/// 値の中の位置（instance location）と、違反したキーワードの位置（keyword location）は、分かるときだけ持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    code: ErrorCode,
    path: String,
    message: String,
    next_action: String,
    instance_location: Option<Pointer>,
    keyword_location: Option<Box<str>>,
    line: Option<u32>,
}

impl Failure {
    pub fn new(code: ErrorCode, path: &str, message: String, next_action: &str) -> Self {
        Self {
            code,
            path: path.to_owned(),
            message,
            next_action: next_action.to_owned(),
            instance_location: None,
            keyword_location: None,
            line: None,
        }
    }

    /// スキーマへの違反 1 件から作る。位置（instance location と keyword location）を持つ。
    /// `label` は、違反した値の出どころの名前（ファイルの path や「渡した --patch の JSON」）。
    pub fn schema_violation(label: &str, violation: &Violation) -> Self {
        let instance = violation.instance_location();
        let keyword = violation.keyword_location();
        Self::new(
            ErrorCode::SchemaViolation,
            label,
            format!(
                "{label} の {instance} が {keyword} に違反している：{}",
                violation.message()
            ),
            &format!("{label} の \"{instance}\" を {keyword} に合うように直す"),
        )
        .with_instance_location(instance.clone())
        .with_keyword_location(keyword.to_owned())
    }

    /// 違反した値の位置を持たせる。
    #[must_use]
    pub fn with_instance_location(mut self, location: Pointer) -> Self {
        self.instance_location = Some(location);
        self
    }

    /// 違反したキーワードの位置を持たせる。
    #[must_use]
    pub fn with_keyword_location(mut self, location: String) -> Self {
        self.keyword_location = Some(location.into_boxed_str());
        self
    }

    /// 違反したテンプレートのファイルの中の行（1 から）を持たせる。
    #[must_use]
    pub fn with_line(mut self, line: u32) -> Self {
        self.line = Some(line);
        self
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

    /// 違反した値の位置。分からなければ `None`。
    pub fn instance_location(&self) -> Option<&Pointer> {
        self.instance_location.as_ref()
    }

    /// 違反したキーワードの位置。分からなければ `None`。
    pub fn keyword_location(&self) -> Option<&str> {
        self.keyword_location.as_deref()
    }

    /// 違反したテンプレートのファイルの中の行（1 から）。分からなければ `None`。
    pub fn line(&self) -> Option<u32> {
        self.line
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

    #[test]
    fn 作った直後の失敗は位置を持たない() {
        let failure = Failure::new(ErrorCode::HashMismatch, "a.json", "x".to_owned(), "y");
        assert_eq!(
            (failure.instance_location(), failure.keyword_location()),
            (None, None)
        );
    }

    #[test]
    fn 位置を足すと_getter_で返る() {
        let failure = Failure::new(ErrorCode::PatchNotApplicable, "", "x".to_owned(), "y")
            .with_instance_location(Pointer::new("/a/0").unwrap())
            .with_keyword_location("urn:x#/required".to_owned());
        assert_eq!(
            (
                failure.instance_location().map(Pointer::as_str),
                failure.keyword_location()
            ),
            (Some("/a/0"), Some("urn:x#/required"))
        );
    }

    #[test]
    fn 行を足すと_getter_で返り_足さなければ無い() {
        let plain = Failure::new(ErrorCode::TemplateInvalid, "t.html", "x".to_owned(), "y");
        let lined = plain.clone().with_line(3);
        assert_eq!((plain.line(), lined.line()), (None, Some(3)));
    }

    #[test]
    fn 違反から作った失敗は_位置と直し方を持つ() {
        let violation = Violation::new(
            Pointer::new("/title").unwrap(),
            "urn:example:memo:v1#/properties/title/minLength".to_owned(),
            "minLength: got 0, want 1".to_owned(),
        );
        let failure = Failure::schema_violation("memo.json", &violation);
        assert_eq!(
            (
                failure.code(),
                failure.instance_location().map(Pointer::as_str),
                failure.keyword_location(),
                failure.next_action(),
            ),
            (
                ErrorCode::SchemaViolation,
                Some("/title"),
                Some("urn:example:memo:v1#/properties/title/minLength"),
                "memo.json の \"/title\" を urn:example:memo:v1#/properties/title/minLength に合うように直す",
            )
        );
    }
}
