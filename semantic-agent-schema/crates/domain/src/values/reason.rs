/// 値オブジェクト Reason。書く操作の理由の文。決まりの目的（why）と取り違えないための型である。
/// 空かどうかは見ない。空の理由は、入口の JSON Schema が断る。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason(String);

impl Reason {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 文をそのまま持つ() {
        assert_eq!(Reason::new("題名を週次に直す").as_str(), "題名を週次に直す");
    }
}
