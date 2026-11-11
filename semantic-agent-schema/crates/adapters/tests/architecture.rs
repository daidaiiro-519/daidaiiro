//! アンチパターンを文字列で確かめる試験。domain と application のソースだけを見る。

use std::fs;
use std::path::{Path, PathBuf};

const CHECKED_CRATES: [&str; 2] = ["domain", "application"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

fn sources(crates: &[&str]) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    for name in crates {
        rust_files(
            &workspace_root().join("crates").join(name).join("src"),
            &mut files,
        );
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            (path, strip_comments(&text))
        })
        .collect()
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `word` が単語として現れる行を `path:行` で返す。
fn find_word(files: &[(PathBuf, String)], word: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for (path, text) in files {
        for (index, line) in text.lines().enumerate() {
            let mut rest = line;
            let mut offset = 0;
            while let Some(at) = rest.find(word) {
                let start = offset + at;
                let before = line[..start].chars().next_back();
                let after = line[start + word.len()..].chars().next();
                if !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char) {
                    hits.push(format!("{}:{}", path.display(), index + 1));
                    break;
                }
                offset = start + word.len();
                rest = &line[offset..];
            }
        }
    }
    hits
}

/// `impl Deref for ...` ・ `impl DerefMut for ...` ・ `impl std::ops::Deref for ...` の行。
fn deref_impls(files: &[(PathBuf, String)]) -> Vec<String> {
    let mut hits = Vec::new();
    for word in ["Deref", "DerefMut"] {
        for hit in find_word(files, word) {
            hits.push(hit);
        }
    }
    hits.sort();
    hits
}

#[test]
fn domain_and_application_have_no_deref_impls() {
    let hits = deref_impls(&sources(&CHECKED_CRATES));
    assert!(hits.is_empty(), "Deref ・ DerefMut が見つかった: {hits:?}");
}

#[test]
fn domain_and_application_have_no_dyn() {
    let hits = find_word(&sources(&CHECKED_CRATES), "dyn");
    assert!(hits.is_empty(), "dyn が見つかった: {hits:?}");
}

fn sample(text: &str) -> Vec<(PathBuf, String)> {
    vec![(PathBuf::from("sample.rs"), strip_comments(text))]
}

#[test]
fn scanner_detects_deref_and_dyn() {
    let deref = sample("impl std::ops::Deref for A {}\nimpl DerefMut for A {}");
    assert_eq!(deref_impls(&deref).len(), 2);
    assert_eq!(find_word(&sample("let x: Box<dyn Foo>;"), "dyn").len(), 1);
    assert!(find_word(&sample("// dyn は書かない\nlet dynamic = 1;"), "dyn").is_empty());
}

// ---- 構成（ディレクトリ）----

/// `dir` の直下の、ファイルの名前（昇順）。
fn file_names(dir: &Path) -> Vec<String> {
    entry_names(dir, false)
}

/// `dir` の直下の、サブディレクトリの名前（昇順）。
fn directory_names(dir: &Path) -> Vec<String> {
    entry_names(dir, true)
}

fn entry_names(dir: &Path, directories: bool) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir() == directories)
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// 許す名前に入らない名前を、`場所: 名前` で返す。
fn unexpected(place: &str, found: &[String], allowed: &[&str]) -> Vec<String> {
    found
        .iter()
        .filter(|name| !allowed.contains(&name.as_str()))
        .map(|name| format!("{place}: {name}"))
        .collect()
}

fn src_of(name: &str) -> PathBuf {
    workspace_root().join("crates").join(name).join("src")
}

/// domain/src の直下は、lib.rs と failure.rs だけのファイルと、4 つのサブディレクトリ。
fn domain_layout_problems() -> Vec<String> {
    let src = src_of("domain");
    let mut problems = unexpected(
        "domain/src のファイル",
        &file_names(&src),
        &["lib.rs", "failure.rs"],
    );
    problems.extend(unexpected(
        "domain/src のサブディレクトリ",
        &directory_names(&src),
        &["aggregates", "values", "services", "support"],
    ));
    problems
}

/// application/src の直下は lib.rs だけのファイルと、ports ・ use_cases ・ events の 3 つのサブディレクトリ。
/// use_cases の直下のサブディレクトリは、rendering ・ history ・ search だけ。
fn application_layout_problems() -> Vec<String> {
    let src = src_of("application");
    let mut problems = unexpected("application/src のファイル", &file_names(&src), &["lib.rs"]);
    problems.extend(unexpected(
        "application/src のサブディレクトリ",
        &directory_names(&src),
        &["ports", "use_cases", "events"],
    ));
    problems.extend(unexpected(
        "application/src/use_cases のサブディレクトリ",
        &directory_names(&src.join("use_cases")),
        &["rendering", "history", "search"],
    ));
    problems
}

/// adapters/src の直下のサブディレクトリは、inbound ・ outbound ・ budget ・ bin だけ。
fn adapters_layout_problems() -> Vec<String> {
    unexpected(
        "adapters/src のサブディレクトリ",
        &directory_names(&src_of("adapters")),
        &["inbound", "outbound", "budget", "bin"],
    )
}

/// published-language/ に置かないファイル（`$id` の表と、エラーコードの一覧）で、置いてあるもの。
fn retired_published_files() -> Vec<String> {
    let found = file_names(&workspace_root().join("published-language"));
    ["ids.json", "error-codes.json"]
        .iter()
        .filter(|name| found.iter().any(|file| file == *name))
        .map(|name| format!("published-language/{name}"))
        .collect()
}

#[test]
fn domain_src_has_only_the_decided_layout() {
    assert_eq!(domain_layout_problems(), Vec::<String>::new());
}

#[test]
fn application_src_has_only_the_decided_layout() {
    assert_eq!(application_layout_problems(), Vec::<String>::new());
}

#[test]
fn adapters_src_has_inbound_outbound_budget_bin_only() {
    assert_eq!(adapters_layout_problems(), Vec::<String>::new());
}

#[test]
fn published_language_has_no_ids_and_no_error_codes_list() {
    assert_eq!(retired_published_files(), Vec::<String>::new());
}

#[test]
fn layout_check_reports_names_outside_the_allowed_set() {
    let found = vec!["lib.rs".to_owned(), "extra.rs".to_owned()];
    assert_eq!(
        unexpected("domain/src のファイル", &found, &["lib.rs", "failure.rs"]),
        vec!["domain/src のファイル: extra.rs".to_owned()]
    );
}
