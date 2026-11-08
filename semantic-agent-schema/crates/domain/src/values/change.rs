use crate::values::pointer::Pointer;

/// change の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeOp {
    Add,
    Remove,
    Replace,
}

/// 値オブジェクト Change。1つの instance location の変更前と変更後の値（JSON の文字列）を持つ。
/// 種類ごとの作る関数が、add は変更後だけ・remove は変更前だけ・replace は両方を持つ形を保証する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    location: Pointer,
    op: ChangeOp,
    before: Option<String>,
    after: Option<String>,
}

impl Change {
    pub fn add(location: Pointer, after: String) -> Self {
        Self {
            location,
            op: ChangeOp::Add,
            before: None,
            after: Some(after),
        }
    }

    pub fn remove(location: Pointer, before: String) -> Self {
        Self {
            location,
            op: ChangeOp::Remove,
            before: Some(before),
            after: None,
        }
    }

    pub fn replace(location: Pointer, before: String, after: String) -> Self {
        Self {
            location,
            op: ChangeOp::Replace,
            before: Some(before),
            after: Some(after),
        }
    }

    pub fn instance_location(&self) -> &Pointer {
        &self.location
    }

    pub fn op(&self) -> ChangeOp {
        self.op
    }

    pub fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }

    pub fn after(&self) -> Option<&str> {
        self.after.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> Pointer {
        Pointer::new(value).unwrap()
    }

    #[test]
    fn 種類ごとに変更前と変更後の有無が決まる() {
        let add = Change::add(at("/a"), "1".to_owned());
        assert_eq!(
            (add.op(), add.before(), add.after()),
            (ChangeOp::Add, None, Some("1"))
        );

        let remove = Change::remove(at("/a"), "1".to_owned());
        assert_eq!(
            (remove.op(), remove.before(), remove.after()),
            (ChangeOp::Remove, Some("1"), None)
        );

        let replace = Change::replace(at("/a"), "1".to_owned(), "2".to_owned());
        assert_eq!(
            (replace.op(), replace.before(), replace.after()),
            (ChangeOp::Replace, Some("1"), Some("2"))
        );
        assert_eq!(replace.instance_location().as_str(), "/a");
    }
}
