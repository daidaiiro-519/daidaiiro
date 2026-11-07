//! 次にすることとして AI へ返すコマンド行。コマンド行の引数（--schemas）は、呼び出し側が渡す。

use semantic_agent_schema_domain::Path;

/// 呼び出し側のコマンド行の文脈。次にすることのコマンド行を組むのに使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextCommands {
    /// `--schemas` に渡されたディレクトリ。
    pub schema_directories: Vec<String>,
}

const PROGRAM: &str = "semantic-agent-schema";

impl NextCommands {
    fn schema_directories_flag(&self) -> String {
        // --schemas は繰り返して渡す（1つのフラグに複数の値を続けない）。
        self.schema_directories
            .iter()
            .map(|directory| format!("--schemas {directory}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// 作成の response を渡すコマンド行。
    pub(crate) fn create(&self, path: &str) -> String {
        format!(
            "{PROGRAM} create {path} {} --json '<response の形に従う JSON ドキュメント>'",
            self.schema_directories_flag()
        )
    }

    /// 更新の response を渡すコマンド行。
    pub(crate) fn update(&self, path: &str) -> String {
        format!(
            "{PROGRAM} update {path} {} --patch '<response の形に従う JSON Patch>'",
            self.schema_directories_flag()
        )
    }

    /// 書いたあとに意味的な検証へ進むコマンド行。
    pub(crate) fn semantic_validate(&self, path: &str) -> String {
        format!(
            "{PROGRAM} semantic validate {path} {}",
            self.schema_directories_flag()
        )
    }

    /// 更新の prompt の依頼（AI の判定の違反を直す）。
    pub(crate) fn semantic_update(&self, path: &str) -> String {
        format!(
            "{PROGRAM} semantic update {path} {}",
            self.schema_directories_flag()
        )
    }

    /// 機械的な違反を JSON Patch で直す update のコマンド行。
    pub(crate) fn update_violated(&self, path: &str) -> String {
        format!(
            "{PROGRAM} update {path} {} --patch '<violated の instance location を直す JSON Patch>'",
            self.schema_directories_flag()
        )
    }

    /// 検索の response（matches）を渡すコマンド行。
    pub(crate) fn search_matches(&self, paths: &[Path]) -> String {
        let paths: Vec<&str> = paths.iter().map(Path::as_str).collect();
        format!(
            "{PROGRAM} search {} --matches '<response の形に従う JSON>'",
            paths.join(" ")
        )
    }

    /// 判定の response を渡すコマンド行。
    pub(crate) fn judge(&self, path: &str) -> String {
        format!(
            "{PROGRAM} validate {path} {} --judgments '<response の形に従う JSON>'",
            self.schema_directories_flag()
        )
    }
}
