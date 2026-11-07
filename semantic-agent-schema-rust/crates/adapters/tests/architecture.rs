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
