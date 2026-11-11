//! Git（`git` コマンド）。working tree の根と共通ディレクトリを求める rev-parse と、path の HEAD の内容を読む処理を、
//! この 1 か所に持つ。`Commits` ポートの実装でもある。外部 crate は使わず、`std::process` で呼ぶ。

use std::path::{Path as FsPath, PathBuf};
use std::process;

use semantic_agent_schema_application::ports::Commits;
use semantic_agent_schema_domain::{ErrorCode, Failure, Path};

/// working tree の根と、操作の記録のファイルと、書く操作のロックのファイル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub root: PathBuf,
    pub records_file: PathBuf,
    pub lock_file: PathBuf,
}

/// `git rev-parse` で working tree の根と共通ディレクトリを求める。
/// 記録のファイルとロックのファイルは、共通ディレクトリの下（`semantic-agent-schema/`）に置く。
pub fn locate(cwd: &FsPath) -> Result<Workspace, Failure> {
    let not_in_git = |detail: String| {
        Failure::new(
            ErrorCode::NotInGit,
            "",
            format!("Git の working tree の中ではない（{detail}）"),
            "Git のリポジトリの working tree の中で実行する",
        )
    };
    let output = process::Command::new("git")
        .current_dir(cwd)
        .args([
            "rev-parse",
            "--show-toplevel",
            "--path-format=absolute",
            "--git-common-dir",
        ])
        .output()
        .map_err(|error| not_in_git(error.to_string()))?;
    if !output.status.success() {
        return Err(not_in_git(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    match (lines.next(), lines.next()) {
        (Some(root), Some(common)) => {
            let directory = PathBuf::from(common).join("semantic-agent-schema");
            Ok(Workspace {
                root: PathBuf::from(root),
                records_file: directory.join("records.sqlite"),
                lock_file: directory.join("write.lock"),
            })
        }
        _ => Err(not_in_git("git の出力を読めない".to_owned())),
    }
}

/// 最後のコミットを読む Commits。`root` は working tree の根の絶対パス。
#[derive(Debug, Clone)]
pub struct GitCommits {
    root: PathBuf,
}

impl GitCommits {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Commits for GitCommits {
    /// `git cat-file blob HEAD:<path>` で、変換を通さない内容を読む。
    /// コミットが無い ・ path が HEAD に無いときは、git が失敗を返すので `None` にする。
    fn head_content(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        let output = process::Command::new("git")
            .current_dir(&self.root)
            .args(["cat-file", "blob"])
            .arg(format!("HEAD:{}", path.as_str()))
            .output()
            .map_err(|error| {
                Failure::new(
                    ErrorCode::NotInGit,
                    path.as_str(),
                    format!("git を実行できない（{error}）"),
                    "git を使える状態にして、同じコマンドをもう一度実行する",
                )
            })?;
        Ok(output.status.success().then_some(output.stdout))
    }
}
