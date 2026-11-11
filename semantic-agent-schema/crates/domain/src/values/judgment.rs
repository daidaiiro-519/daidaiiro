use std::fmt;

use crate::failure::{ErrorCode, Failure};
use crate::values::hash::ContentHash;
use crate::values::judgment_target::JudgmentTarget;

/// 判定の結論。値は judgment-response.schema.json の `verdict` の enum と同じ（試験が一致を確かめる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// 満たした。
    Verified,
    /// 違反した。
    Violated,
    /// 確かめられなかった。
    Unverified,
}

impl Verdict {
    pub const ALL: [Verdict; 3] = [Verdict::Verified, Verdict::Violated, Verdict::Unverified];

    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Verified => "verified",
            Verdict::Violated => "violated",
            Verdict::Unverified => "unverified",
        }
    }

    /// response の文字列から作る。値が違えば `response_mismatch` の Failure を返す。
    pub fn parse(value: &str) -> Result<Self, Failure> {
        Self::ALL
            .into_iter()
            .find(|verdict| verdict.as_str() == value)
            .ok_or_else(|| {
                Failure::new(
                    ErrorCode::ResponseMismatch,
                    "",
                    format!("verdict {value:?} は verified ・ violated ・ unverified のどれでもない"),
                    "verdict を verified ・ violated ・ unverified のどれかにして、同じコマンドをもう一度実行する",
                )
            })
    }
}

/// 判定した者。値は event.schema.json の judgment の `by` の enum と同じ（試験が一致を確かめる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JudgedBy {
    /// 機械的な検証。
    Machine,
    /// AI の判定。
    Ai,
}

impl JudgedBy {
    pub const ALL: [JudgedBy; 2] = [JudgedBy::Machine, JudgedBy::Ai];

    pub fn as_str(self) -> &'static str {
        match self {
            JudgedBy::Machine => "machine",
            JudgedBy::Ai => "ai",
        }
    }
}

/// 判定の id。判定の対象と、判定の内容（verdict ・ by ・ reason）から決まるハッシュ。
/// 同じ対象への同じ内容の判定は、同じ id になる（追記が重複しても害がない）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JudgmentId(ContentHash);

impl JudgmentId {
    /// 記録に残った文字列から作る。形が違えば `hash_malformed` の Failure を返す。
    pub fn parse(value: &str) -> Result<Self, Failure> {
        ContentHash::parse(value).map(Self)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// 32 バイトの値。
    pub fn to_digest(&self) -> [u8; 32] {
        self.0.to_digest()
    }
}

impl fmt::Display for JudgmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 値オブジェクト Judgment。判定の対象（`JudgmentTarget`）についての、変わらない事実。
/// 守る不変条件は、reason が空でないこと（response の schema も minLength 1 を求める）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgment {
    target: JudgmentTarget,
    verdict: Verdict,
    by: JudgedBy,
    reason: String,
}

impl Judgment {
    /// reason が空なら `response_mismatch` の Failure を返す。
    pub fn new(
        target: JudgmentTarget,
        verdict: Verdict,
        by: JudgedBy,
        reason: &str,
    ) -> Result<Self, Failure> {
        if reason.is_empty() {
            return Err(Failure::new(
                ErrorCode::ResponseMismatch,
                "",
                "判定の reason が空である".to_owned(),
                "値を引用し、rule を満たすかに「はい ・ いいえ」で答え、根拠を reason に書いて、同じコマンドをもう一度実行する",
            ));
        }
        Ok(Self {
            target,
            verdict,
            by,
            reason: reason.to_owned(),
        })
    }

    pub fn target(&self) -> &JudgmentTarget {
        &self.target
    }

    pub fn verdict(&self) -> Verdict {
        self.verdict
    }

    pub fn by(&self) -> JudgedBy {
        self.by
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// 対象と内容から決まる id。
    pub fn id(&self) -> JudgmentId {
        let mut bytes = Vec::new();
        push_field(&mut bytes, self.target.id().as_str().as_bytes());
        push_field(&mut bytes, self.verdict.as_str().as_bytes());
        push_field(&mut bytes, self.by.as_str().as_bytes());
        push_field(&mut bytes, self.reason.as_bytes());
        JudgmentId(ContentHash::of(&bytes))
    }
}

/// 長さ（4 バイト）＋ 内容。欄の境目が曖昧にならない。
pub(crate) fn push_field(bytes: &mut Vec<u8>, field: &[u8]) {
    bytes.extend_from_slice(&(field.len() as u32).to_be_bytes());
    bytes.extend_from_slice(field);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::path::Path;
    use crate::values::pointer::Pointer;

    fn target(value: &[u8]) -> JudgmentTarget {
        JudgmentTarget::new(
            ContentHash::of(b"query"),
            "rule",
            Path::new("a.json").unwrap(),
            Pointer::new("/x").unwrap(),
            ContentHash::of(value),
        )
    }

    #[test]
    fn verdict_は_文字列と相互に変換できる() {
        let wrong: Vec<&str> = Verdict::ALL
            .iter()
            .filter(|v| Verdict::parse(v.as_str()) != Ok(**v))
            .map(|v| v.as_str())
            .collect();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn 知らない_verdict_は_response_mismatch() {
        let failure = Verdict::parse("not-judged").unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ResponseMismatch);
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn reason_が空の判定は作れない() {
        let failure = Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Ai, "").unwrap_err();
        assert_eq!(failure.code(), ErrorCode::ResponseMismatch);
        assert!(!failure.next_action().is_empty());
    }

    #[test]
    fn 判定の_id_は_対象と内容で決まる() {
        let base = Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Ai, "ok").unwrap();
        let same = Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Ai, "ok").unwrap();
        let others = [
            Judgment::new(target(b"2"), Verdict::Verified, JudgedBy::Ai, "ok").unwrap(),
            Judgment::new(target(b"1"), Verdict::Violated, JudgedBy::Ai, "ok").unwrap(),
            Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Machine, "ok").unwrap(),
            Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Ai, "ng").unwrap(),
        ];
        let same_ids: Vec<usize> = others
            .iter()
            .enumerate()
            .filter(|(_, other)| other.id() == base.id())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(same_ids, Vec::<usize>::new());
        assert_eq!(same.id(), base.id());
    }

    #[test]
    fn 判定の_id_は_parse_で戻り_形が違えば_hash_malformed() {
        let id = Judgment::new(target(b"1"), Verdict::Verified, JudgedBy::Ai, "ok")
            .unwrap()
            .id();
        assert_eq!(JudgmentId::parse(id.as_str()), Ok(id));
        assert_eq!(
            JudgmentId::parse("x").unwrap_err().code(),
            ErrorCode::HashMalformed
        );
    }
}
