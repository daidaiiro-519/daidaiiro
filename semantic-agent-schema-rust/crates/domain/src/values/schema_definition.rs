/// 具体スキーマが参照する定義 1 件。`$id` と、スキーマの内容（JSON の文字列）を持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaDefinition {
    id: String,
    content: String,
}

impl SchemaDefinition {
    pub fn new(id: String, content: String) -> Self {
        Self { id, content }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn content(&self) -> &str {
        &self.content
    }
}
