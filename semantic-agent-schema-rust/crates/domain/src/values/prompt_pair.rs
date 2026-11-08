use crate::values::pointer::Pointer;

/// x-prompt の組。値の評価で通った、x-prompt を持つサブスキーマの位置（resource つき）と、それが当たった値の位置。
/// 通らなかった枝の x-prompt は、組にならない。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PromptPair {
    schema_location: String,
    instance_location: Pointer,
}

impl PromptPair {
    pub fn new(schema_location: String, instance_location: Pointer) -> Self {
        Self {
            schema_location,
            instance_location,
        }
    }

    /// x-prompt を持つサブスキーマの位置。例 `urn:example:address:v1#/properties/city`。
    pub fn schema_location(&self) -> &str {
        &self.schema_location
    }

    /// その x-prompt が当たった値の位置。
    pub fn instance_location(&self) -> &Pointer {
        &self.instance_location
    }
}
