use crate::values::pointer::Pointer;

/// 違反。値が、スキーマのどのキーワードにどう違反したかの 1 件。
/// instance location は値の位置、keyword location は違反したキーワードの位置（`$id` ＋ `#` ＋ JSON Pointer）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    instance_location: Pointer,
    keyword_location: String,
    message: String,
}

impl Violation {
    pub fn new(instance_location: Pointer, keyword_location: String, message: String) -> Self {
        Self {
            instance_location,
            keyword_location,
            message,
        }
    }

    /// 違反した値の位置。
    pub fn instance_location(&self) -> &Pointer {
        &self.instance_location
    }

    /// 違反したキーワードの位置。例 `urn:example:memo:v1#/properties/title/minLength`。
    pub fn keyword_location(&self) -> &str {
        &self.keyword_location
    }

    /// 違反の文面。例 `minLength: got 0, want 1`。
    pub fn message(&self) -> &str {
        &self.message
    }
}
