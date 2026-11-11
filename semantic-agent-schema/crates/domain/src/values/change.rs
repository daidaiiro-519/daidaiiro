use crate::values::judgment::JudgmentId;
use crate::values::pointer::Pointer;
use crate::values::reason::Reason;

/// change の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeOp {
    Add,
    Remove,
    Replace,
}

/// 値オブジェクト Change。1つの instance location の変更前と変更後の値（JSON の文字列）と、変えた理由を持つ。
/// 種類ごとの作る関数が、add は変更後だけ・remove は変更前だけ・replace は両方を持つ形を保証する。
/// どの作る関数も理由を要るので、理由の無い change は作れない。
/// 同じ位置の violated の判定を直したときは、その判定の id を持つ（`fixing`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    location: Pointer,
    op: ChangeOp,
    before: Option<String>,
    after: Option<String>,
    reason: Reason,
    fixed: Option<JudgmentId>,
}

impl Change {
    /// 理由を渡さずには作れない。
    ///
    /// ```compile_fail
    /// use semantic_agent_schema_domain::{Change, Pointer};
    /// let _ = Change::add(Pointer::new("/a").unwrap(), "1".to_owned());
    /// ```
    pub fn add(location: Pointer, after: String, reason: Reason) -> Self {
        Self {
            location,
            op: ChangeOp::Add,
            before: None,
            after: Some(after),
            reason,
            fixed: None,
        }
    }

    pub fn remove(location: Pointer, before: String, reason: Reason) -> Self {
        Self {
            location,
            op: ChangeOp::Remove,
            before: Some(before),
            after: None,
            reason,
            fixed: None,
        }
    }

    pub fn replace(location: Pointer, before: String, after: String, reason: Reason) -> Self {
        Self {
            location,
            op: ChangeOp::Replace,
            before: Some(before),
            after: Some(after),
            reason,
            fixed: None,
        }
    }

    /// 直した違反の判定を結んだ change を返す。
    pub fn fixing(self, judgment: JudgmentId) -> Self {
        Self {
            fixed: Some(judgment),
            ..self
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

    pub fn reason(&self) -> &Reason {
        &self.reason
    }

    /// 直した違反の判定。結んでいなければ `None`。
    pub fn fixed(&self) -> Option<&JudgmentId> {
        self.fixed.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> Pointer {
        Pointer::new(value).unwrap()
    }

    fn why() -> Reason {
        Reason::new("理由")
    }

    #[test]
    fn 種類ごとに変更前と変更後の有無が決まる() {
        let add = Change::add(at("/a"), "1".to_owned(), why());
        assert_eq!(
            (add.op(), add.before(), add.after()),
            (ChangeOp::Add, None, Some("1"))
        );

        let remove = Change::remove(at("/a"), "1".to_owned(), why());
        assert_eq!(
            (remove.op(), remove.before(), remove.after()),
            (ChangeOp::Remove, Some("1"), None)
        );

        let replace = Change::replace(at("/a"), "1".to_owned(), "2".to_owned(), why());
        assert_eq!(
            (replace.op(), replace.before(), replace.after()),
            (ChangeOp::Replace, Some("1"), Some("2"))
        );
        assert_eq!(replace.instance_location().as_str(), "/a");
    }

    #[test]
    fn 作ると理由を持ち_直した判定は結ぶまで無い() {
        let change = Change::add(at("/a"), "1".to_owned(), Reason::new("作成する"));
        assert_eq!(
            (change.reason().as_str(), change.fixed()),
            ("作成する", None)
        );
    }
}
