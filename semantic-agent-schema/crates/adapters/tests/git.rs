//! outbound/git（実物の git）の試験。path の HEAD の内容を読む。試験ごとに別の一時の git リポジトリを使う。
//! git が無い環境では、試験は失敗する（git を前提にする）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use semantic_agent_schema_adapters::outbound::git::{GitCommits, locate};
use semantic_agent_schema_application::ports::Commits;
use semantic_agent_schema_domain::Path as DocPath;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// 試験ごとの一時の git リポジトリ。落とすときに消す。
struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("git-{}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let repository = Self(dir.canonicalize().unwrap());
        repository.git(&["init", "-q"]);
        repository
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.0)
            .status()
            .expect("git を起動できない");
        assert!(status.success(), "git {args:?}");
    }

    fn write(&self, path: &str, content: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn head(&self, path: &str) -> Option<Vec<u8>> {
        let commits = GitCommits::new(locate(&self.0).unwrap().root);
        commits.head_content(&DocPath::new(path).unwrap()).unwrap()
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn コミットが無ければ_none() {
    let repository = Repository::new();
    repository.write("a.json", "{}");
    assert_eq!(repository.head("a.json"), None);
}

#[test]
fn path_が_head_に無ければ_none() {
    let repository = Repository::new();
    repository.write("a.json", "{}");
    repository.commit_all("最初");
    repository.write("b.json", "{}");
    assert_eq!(repository.head("b.json"), None);
}

#[test]
fn コミットした内容を返す() {
    let repository = Repository::new();
    repository.write("dir/a.json", "{\"a\": 1}\n");
    repository.commit_all("最初");
    assert_eq!(
        repository.head("dir/a.json"),
        Some(b"{\"a\": 1}\n".to_vec())
    );
}

#[test]
fn 作業ツリーで直しても_head_の内容は変わらない() {
    let repository = Repository::new();
    repository.write("a.json", "{\"a\": 1}\n");
    repository.commit_all("最初");
    repository.write("a.json", "{\"a\": 2}\n");
    assert_eq!(repository.head("a.json"), Some(b"{\"a\": 1}\n".to_vec()));
}

#[test]
fn 最後のコミットの内容を返す() {
    let repository = Repository::new();
    repository.write("a.json", "{\"a\": 1}\n");
    repository.commit_all("最初");
    repository.write("a.json", "{\"a\": 2}\n");
    repository.commit_all("次");
    assert_eq!(repository.head("a.json"), Some(b"{\"a\": 2}\n".to_vec()));
}

#[test]
fn rev_parse_は_working_tree_の根と記録の場所を求める() {
    let repository = Repository::new();
    let workspace = locate(&repository.0).unwrap();
    assert_eq!(
        (
            workspace.root.canonicalize().unwrap(),
            workspace
                .records_file
                .ends_with("semantic-agent-schema/records.sqlite")
        ),
        (repository.0.clone(), true)
    );
}
