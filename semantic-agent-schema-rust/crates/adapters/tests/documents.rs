//! FsDocuments の試験。実際のファイルで、書く ・ 読む ・ 失敗したときに書きかけが残らないことを確かめる。
//! 試験ごとに別の一時ディレクトリを作る。検査の関数は、問題の一覧を返す。

mod common;

use std::fs;
use std::path::{Path as FsPath, PathBuf};

use common::{TestDir, unmet};
use semantic_agent_schema_adapters::outbound::documents::FsDocuments;
use semantic_agent_schema_application::ports::Documents;
use semantic_agent_schema_domain::{ErrorCode, Failure, Path};

fn path(value: &str) -> Path {
    Path::new(value).unwrap()
}

/// 一時ファイル → fsync → 名前の変更の順に書く。ユースケースの書き込みと同じ順である。
fn write_all(documents: &mut FsDocuments, target: &Path, content: &[u8]) -> Result<(), Failure> {
    documents.write_temporary(target, content)?;
    documents.sync_temporary(target)?;
    documents.rename_temporary(target)
}

/// 根の下にある、`.tmp` で終わるファイルの相対パス。
fn temporaries(root: &FsPath) -> Vec<String> {
    let mut found = Vec::new();
    collect(root, root, &mut found);
    found
}

fn collect(root: &FsPath, dir: &FsPath, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry_path: PathBuf = entry.unwrap().path();
        if entry_path.is_dir() {
            collect(root, &entry_path, found);
        } else if entry_path.extension().is_some_and(|ext| ext == "tmp") {
            let relative = entry_path.strip_prefix(root).unwrap();
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn code_of(result: Result<(), Failure>) -> Option<ErrorCode> {
    result.err().map(|failure| failure.code())
}

#[test]
fn 書いた内容を読める() {
    let dir = TestDir::new("fs-write-read");
    let mut documents = dir.documents();
    write_all(&mut documents, &path("a.json"), b"{\"a\":1}").unwrap();
    let problems = unmet(&[
        (
            "読むと書いた内容",
            documents.read(&path("a.json")).unwrap() == Some(b"{\"a\":1}".to_vec()),
        ),
        (
            "ファイルとしても在る",
            dir.read("a.json").as_deref() == Some("{\"a\":1}"),
        ),
        ("一時ファイルが残らない", temporaries(dir.root()).is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 無い文書は_none() {
    let dir = TestDir::new("fs-read-missing");
    assert_eq!(dir.documents().read(&path("missing.json")).unwrap(), None);
}

#[test]
fn 親ディレクトリが無くても書ける() {
    let dir = TestDir::new("fs-parents");
    let mut documents = dir.documents();
    write_all(&mut documents, &path("a/b/c.json"), b"[]").unwrap();
    let problems = unmet(&[
        (
            "OS のパスで入れ子の位置に在る",
            fs::read(dir.root().join("a").join("b").join("c.json")).unwrap() == b"[]",
        ),
        ("一時ファイルが残らない", temporaries(dir.root()).is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 在る文書を新しい内容に置き換えられる() {
    let dir = TestDir::new("fs-replace");
    let mut documents = dir.documents();
    write_all(&mut documents, &path("a.json"), b"old").unwrap();
    write_all(&mut documents, &path("a.json"), b"new").unwrap();
    assert_eq!(dir.read("a.json").as_deref(), Some("new"));
}

#[test]
fn 一時ファイルへ書いた時点では_文書は変わらない() {
    let dir = TestDir::new("fs-temporary-only");
    let mut documents = dir.documents();
    write_all(&mut documents, &path("sub/a.json"), b"old").unwrap();
    documents
        .write_temporary(&path("sub/a.json"), b"new")
        .unwrap();
    let problems = unmet(&[
        (
            "文書は古い内容のまま",
            documents.read(&path("sub/a.json")).unwrap() == Some(b"old".to_vec()),
        ),
        (
            "一時ファイルは文書と同じディレクトリに在る",
            temporaries(dir.root()) == vec!["sub/a.json.tmp".to_owned()],
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 名前の変更が失敗しても_文書は書きかけにならず_一時ファイルを消せる() {
    let dir = TestDir::new("fs-rename-fails");
    // 行き先がディレクトリだと、ファイルの名前の変更は Unix でも Windows でも失敗する。
    fs::create_dir_all(dir.root().join("a.json")).unwrap();
    fs::write(dir.root().join("a.json").join("keep.txt"), "keep").unwrap();
    let mut documents = dir.documents();
    let target = path("a.json");
    documents.write_temporary(&target, b"new").unwrap();
    documents.sync_temporary(&target).unwrap();
    let renamed = documents.rename_temporary(&target);
    let leftover_before_cleanup = temporaries(dir.root());
    documents.remove_temporary(&target).unwrap();
    let problems = unmet(&[
        (
            "名前の変更は file_unwritable",
            code_of(renamed) == Some(ErrorCode::FileUnwritable),
        ),
        (
            "失敗した直後は一時ファイルが在る",
            leftover_before_cleanup == vec!["a.json.tmp".to_owned()],
        ),
        (
            "片付けたあとは一時ファイルが無い",
            temporaries(dir.root()).is_empty(),
        ),
        (
            "行き先は元のまま",
            fs::read_to_string(dir.root().join("a.json").join("keep.txt")).unwrap() == "keep",
        ),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn 一時ファイルが無いときの_fsync_は_file_unwritable() {
    let dir = TestDir::new("fs-sync-missing");
    let result = dir.documents().sync_temporary(&path("a.json"));
    assert_eq!(code_of(result), Some(ErrorCode::FileUnwritable));
}

#[test]
fn 名前の変更の前に一時ファイルが無ければ_file_unwritable() {
    let dir = TestDir::new("fs-rename-missing");
    let result = dir.documents().rename_temporary(&path("a.json"));
    assert_eq!(code_of(result), Some(ErrorCode::FileUnwritable));
}

#[test]
fn 一時ファイルが無くても_片付けは成功する() {
    let dir = TestDir::new("fs-remove-missing");
    assert_eq!(
        code_of(dir.documents().remove_temporary(&path("a.json"))),
        None
    );
}

#[test]
fn ディレクトリを文書として読むと_file_unreadable() {
    let dir = TestDir::new("fs-read-directory");
    fs::create_dir_all(dir.root().join("d.json")).unwrap();
    let failure = dir.documents().read(&path("d.json")).unwrap_err();
    let problems = unmet(&[
        (
            "code は file_unreadable",
            failure.code() == ErrorCode::FileUnreadable,
        ),
        ("path を持つ", failure.path() == "d.json"),
        ("次にすることが空でない", !failure.next_action().is_empty()),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// 書けないディレクトリ。落とすときに、消せるよう元の権限に戻す。
#[cfg(unix)]
struct ReadOnly(PathBuf);

#[cfg(unix)]
impl ReadOnly {
    fn new(dir: PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        Self(dir)
    }
}

#[cfg(unix)]
impl Drop for ReadOnly {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

/// 読み取り専用のディレクトリは、root で動かすと書けてしまうので、この試験は一般の利用者で動かす前提である。
#[cfg(unix)]
#[test]
fn 読み取り専用のディレクトリには書けず_書きかけも残らない() {
    let dir = TestDir::new("fs-read-only");
    fs::create_dir_all(dir.root().join("locked")).unwrap();
    let guard = ReadOnly::new(dir.root().join("locked"));
    let mut documents = dir.documents();
    let result = documents.write_temporary(&path("locked/a.json"), b"new");
    let leftovers = temporaries(dir.root());
    let exists = dir.root().join("locked").join("a.json").exists();
    drop(guard);
    let problems = unmet(&[
        (
            "code は file_unwritable",
            code_of(result) == Some(ErrorCode::FileUnwritable),
        ),
        ("一時ファイルが無い", leftovers.is_empty()),
        ("文書が無い", !exists),
    ]);
    assert_eq!(problems, Vec::<String>::new());
}

/// 根の外にあるファイルを指すリンクを、根の下に作る。
#[cfg(unix)]
fn outside_link(dir: &TestDir) {
    let outside = dir.root().join("../outside-for-link");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("o.json"), "{}").unwrap();
    std::os::unix::fs::symlink("../outside-for-link/o.json", dir.root().join("link.json")).unwrap();
    std::os::unix::fs::symlink("../outside-for-link", dir.root().join("out")).unwrap();
}

#[cfg(unix)]
#[test]
fn リンクの先が根の外なら_読めず_path_outside() {
    let dir = TestDir::new("fs-link-read");
    outside_link(&dir);
    let failure = dir.documents().read(&path("link.json")).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::PathOutside);
}

#[cfg(unix)]
#[test]
fn リンクの先が根の外なら_書けず_外には書かない() {
    let dir = TestDir::new("fs-link-write");
    outside_link(&dir);
    let result = write_all(&mut dir.documents(), &path("out/new.json"), b"{}");
    assert_eq!(
        (
            code_of(result),
            dir.root().join("../outside-for-link/new.json").exists()
        ),
        (Some(ErrorCode::PathOutside), false)
    );
}
