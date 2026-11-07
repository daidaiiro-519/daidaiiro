//! 公開された言葉（ワークスペースの根の published-language/）のスキーマ一式。
//! build.rs が生成した表を、名前と `$id` で引ける形にして公開する。

mod generated {
    include!(concat!(env!("OUT_DIR"), "/published_language.rs"));
}

/// 埋め込んだスキーマの名前（ファイル名の `.schema.json` の手前）を、辞書順で。
pub fn schema_names() -> impl Iterator<Item = &'static str> {
    generated::SCHEMAS.iter().map(|(name, _, _)| *name)
}

/// 名前から、`$id` を引く。
pub fn id_by_name(name: &str) -> Option<&'static str> {
    generated::SCHEMAS
        .iter()
        .find(|(candidate, _, _)| *candidate == name)
        .map(|(_, id, _)| *id)
}

/// 名前から、スキーマの文字列を引く。
pub fn schema_by_name(name: &str) -> Option<&'static str> {
    generated::SCHEMAS
        .iter()
        .find(|(candidate, _, _)| *candidate == name)
        .map(|(_, _, text)| *text)
}

/// `$id` から、スキーマの文字列を引く。
pub fn schema_by_id(id: &str) -> Option<&'static str> {
    generated::SCHEMAS
        .iter()
        .find(|(_, candidate, _)| *candidate == id)
        .map(|(_, _, text)| *text)
}

/// error-codes.json の文字列。
pub fn error_codes_json() -> &'static str {
    generated::ERROR_CODES
}

/// ids.json の文字列。
pub fn ids_json() -> &'static str {
    generated::IDS
}
