//! 次にすることとして AI へ返すコマンド行。コマンド行の引数（--schemas）は、呼び出し側が渡す。

/// 呼び出し側のコマンド行の文脈。次にすることのコマンド行を組むのに使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// `--schemas` に渡されたディレクトリ。
    pub schemas: Vec<String>,
}

const PROGRAM: &str = "semantic-agent-schema";

impl Invocation {
    fn schemas_flag(&self) -> String {
        format!("--schemas {}", self.schemas.join(" "))
    }

    /// 作成の response を渡すコマンド行。
    pub(crate) fn create(&self, path: &str) -> String {
        format!(
            "{PROGRAM} create {path} {} --json '<response の形に従う JSON ドキュメント>'",
            self.schemas_flag()
        )
    }

    /// 更新の response を渡すコマンド行。
    pub(crate) fn update(&self, path: &str) -> String {
        format!(
            "{PROGRAM} update {path} {} --patch '<response の形に従う JSON Patch>'",
            self.schemas_flag()
        )
    }

    /// 書いたあとに意味的な検証へ進むコマンド行。
    pub(crate) fn semantic_validate(&self, path: &str) -> String {
        format!("{PROGRAM} semantic validate {path} {}", self.schemas_flag())
    }

    /// 判定の response を渡すコマンド行。
    pub(crate) fn judge(&self, path: &str) -> String {
        format!(
            "{PROGRAM} validate {path} {} --judgments '<response の形に従う JSON>'",
            self.schemas_flag()
        )
    }
}
