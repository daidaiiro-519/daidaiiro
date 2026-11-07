use std::fmt;

use sha2::{Digest, Sha256};

use crate::failure::{ErrorCode, Failure};

const PREFIX: &str = "sha256:";
const HEX_LEN: usize = 64;

/// 値オブジェクト ContentHash。内容のバイト列から決まる値で、形は `sha256:<16進数 64 桁>`。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentHash(String);

impl ContentHash {
    /// 内容のバイト列のハッシュを返す。
    pub fn of(content: &[u8]) -> Self {
        Self::from_digest(&Sha256::digest(content))
    }

    /// SHA-256 の出力（32 バイト）から作る。
    pub(crate) fn from_digest(digest: &[u8]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut text = String::with_capacity(PREFIX.len() + digest.len() * 2);
        text.push_str(PREFIX);
        for byte in digest {
            text.push(char::from(HEX[usize::from(byte >> 4)]));
            text.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        Self(text)
    }

    /// 操作の記録に残った文字列から作る。形が違えば `hash_malformed` の Failure を返す。
    pub fn parse(value: &str) -> Result<Self, Failure> {
        let valid = value.strip_prefix(PREFIX).is_some_and(|hex| {
            hex.len() == HEX_LEN && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
        if !valid {
            return Err(Failure::new(
                ErrorCode::HashMalformed,
                "",
                format!("{value} はハッシュの形でない"),
                "sha256: に続く小文字16進数64桁の文字列を指定し直す",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    /// 内容のハッシュの 32 バイト。作るときに形を確かめてあるので、必ず取り出せる。
    /// 32 バイトの値。保存の列に、文字列でなくこの値を使える。
    pub fn to_digest(&self) -> [u8; 32] {
        let hex = self.0.strip_prefix(PREFIX).unwrap_or_default().as_bytes();
        let nibble = |byte: u8| match byte {
            b'0'..=b'9' => byte - b'0',
            _ => byte.wrapping_sub(b'a').wrapping_add(10),
        };
        let mut digest = [0u8; 32];
        let (pairs, _) = hex.as_chunks::<2>();
        for (slot, [high, low]) in digest.iter_mut().zip(pairs) {
            *slot = nibble(*high) << 4 | nibble(*low);
        }
        digest
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 空の内容のハッシュは既知の値() {
        assert_eq!(
            ContentHash::of(b"").as_str(),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn 作ったハッシュの_32_バイトは_16進に戻せる() {
        let hash = ContentHash::of(b"abc");
        assert_eq!(ContentHash::from_digest(&hash.to_digest()), hash);
    }

    #[test]
    fn 作ったハッシュは_parse_で戻る() {
        let hash = ContentHash::of(b"abc");
        assert_eq!(ContentHash::parse(hash.as_str()), Ok(hash));
    }

    #[test]
    fn 形が違う文字列は拒否する() {
        let hex64 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let cases = [
            String::new(),
            hex64.to_owned(),
            format!("sha256:{}", &hex64[1..]),
            format!("sha256:{}0", hex64),
            format!("sha256:{}", hex64.to_uppercase()),
            format!("sha1:{hex64}"),
        ];
        for input in cases {
            let failure = ContentHash::parse(&input).unwrap_err();
            assert_eq!(failure.code(), ErrorCode::HashMalformed, "入力 {input:?}");
        }
    }
}
