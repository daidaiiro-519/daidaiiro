use std::sync::Arc;

use crate::values::pointer::Pointer;

/// x-prompt の組。値の評価で通った、x-prompt を持つサブスキーマの位置（resource つき）と、それが当たった値の位置。
/// 通らなかった枝の x-prompt は、組にならない。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PromptPair {
    schema_location: Arc<str>,
    instance_location: Pointer,
}

impl PromptPair {
    /// `schema_location` は文字列でも共有の文字列でもよい。同じ位置の組を大量に作るときは、共有の文字列を渡して複製を避ける。
    pub fn new(schema_location: impl Into<Arc<str>>, instance_location: Pointer) -> Self {
        Self {
            schema_location: schema_location.into(),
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn pointer(text: &str) -> Pointer {
        Pointer::new(text).unwrap()
    }

    #[test]
    fn 共有の文字列で作っても_文字列で作った組と等しい() {
        let shared: Arc<str> = Arc::from("urn:t:a#/properties/x");
        let from_shared = PromptPair::new(Arc::clone(&shared), pointer("/x"));
        let from_text = PromptPair::new("urn:t:a#/properties/x".to_owned(), pointer("/x"));
        assert_eq!(from_shared, from_text);
        assert_eq!(from_shared.schema_location(), "urn:t:a#/properties/x");
    }

    #[test]
    fn 共有の文字列で作っても_集合では文字列で作った組と同じ要素になる() {
        let shared: Arc<str> = Arc::from("urn:t:a#/properties/x");
        let pairs: HashSet<PromptPair> = HashSet::from([
            PromptPair::new(Arc::clone(&shared), pointer("/x")),
            PromptPair::new("urn:t:a#/properties/x".to_owned(), pointer("/x")),
            PromptPair::new(shared, pointer("/y")),
        ]);
        assert_eq!(pairs.len(), 2);
    }

    #[test]
    fn 共有の文字列で作った組を複製しても_文字列は増えない() {
        let pair = PromptPair::new("urn:t:a#".to_owned(), pointer(""));
        let copy = pair.clone();
        assert!(std::ptr::eq(
            pair.schema_location().as_ptr(),
            copy.schema_location().as_ptr()
        ));
    }
}
