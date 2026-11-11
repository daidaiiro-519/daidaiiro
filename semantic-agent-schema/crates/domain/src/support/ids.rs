//! 公開された言葉のスキーマの `$id`。各スキーマの `$id` と同じ値で、試験が一致を確かめる。

pub const ABSTRACT: &str = "urn:semantic-agent-schema:abstract:v2";
pub const ARGUMENTS: &str = "urn:semantic-agent-schema:arguments:v2";
pub const DESIGN_SYSTEM: &str = "urn:semantic-agent-schema:design-system:v2";
pub const DESIGN_TOKENS: &str = "urn:semantic-agent-schema:design-tokens:v2";
pub const DIALECT: &str = "urn:semantic-agent-schema:dialect:v2";
pub const ERROR_CODE: &str = "urn:semantic-agent-schema:error-code:v2";
pub const EVENT: &str = "urn:semantic-agent-schema:event:v2";
pub const JUDGMENT_RESPONSE: &str = "urn:semantic-agent-schema:judgment-response:v2";
pub const PATCH: &str = "urn:semantic-agent-schema:patch:v2";
pub const PROMPT: &str = "urn:semantic-agent-schema:prompt:v2";
pub const SEARCH_RESPONSE: &str = "urn:semantic-agent-schema:search-response:v2";
pub const SHARED_DEFINITIONS: &str = "urn:semantic-agent-schema:shared-definitions:v2";
pub const VOCABULARY: &str = "urn:semantic-agent-schema:vocabulary:v2";

/// 全件。名前はスキーマのファイル名（`.schema.json` の手前）。
pub const SCHEMA_NAMES_AND_IDS: [(&str, &str); 13] = [
    ("abstract", ABSTRACT),
    ("arguments", ARGUMENTS),
    ("design-system", DESIGN_SYSTEM),
    ("design-tokens", DESIGN_TOKENS),
    ("dialect", DIALECT),
    ("error-code", ERROR_CODE),
    ("event", EVENT),
    ("judgment-response", JUDGMENT_RESPONSE),
    ("patch", PATCH),
    ("prompt", PROMPT),
    ("search-response", SEARCH_RESPONSE),
    ("shared-definitions", SHARED_DEFINITIONS),
    ("vocabulary", VOCABULARY),
];
