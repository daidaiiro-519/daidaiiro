//! アンチパターンを文字列で確かめる試験。domain と application のソースだけを見る。

#![expect(
    clippy::unwrap_used,
    reason = "試験の補助関数は、失敗したら試験を落としてよい"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const CHECKED_CRATES: [&str; 2] = ["domain", "application"];
const ALL_CRATES: [&str; 3] = ["domain", "application", "adapters"];
/// 実装が1つしかない trait のうち、理由つきで認めるもの。
const SINGLE_IMPLEMENTATION_ALLOWED: [&str; 0] = [];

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

/// 実装が1つ以下の trait の名前と実装の数を返す。
fn single_implementation_traits(files: &[(PathBuf, String)]) -> BTreeMap<String, usize> {
    let mut traits: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_text = String::new();
    for (_, text) in files {
        all_text.push_str(text);
        all_text.push('\n');
        for line in text.lines() {
            let mut words = line
                .split(|c: char| !is_word_char(c))
                .filter(|w| !w.is_empty());
            while let Some(word) = words.next() {
                if word == "trait" {
                    if let Some(name) = words.next() {
                        traits.entry(name.to_owned()).or_insert(0);
                    }
                    break;
                }
            }
        }
    }
    for line in all_text.lines() {
        let words: Vec<&str> = line
            .split(|c: char| !is_word_char(c))
            .filter(|w| !w.is_empty())
            .collect();
        let implemented = words
            .iter()
            .position(|w| *w == "for")
            .and_then(|position| words.get(position.saturating_sub(1)));
        if words.first() == Some(&"impl")
            && let Some(count) = implemented.and_then(|name| traits.get_mut(*name))
        {
            *count += 1;
        }
    }
    traits.into_iter().filter(|(_, count)| *count < 2).collect()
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

#[test]
fn traits_with_a_single_implementation_are_reported() {
    let singles = single_implementation_traits(&sources(&ALL_CRATES));
    for (name, count) in &singles {
        eprintln!("実装が {count} 件の trait: {name}");
    }
    let unexpected: Vec<&String> = singles
        .keys()
        .filter(|name| !SINGLE_IMPLEMENTATION_ALLOWED.contains(&name.as_str()))
        .collect();
    assert!(
        unexpected.is_empty(),
        "実装が2つ未満の trait: {unexpected:?}"
    );
}

fn sample(text: &str) -> Vec<(PathBuf, String)> {
    vec![(PathBuf::from("sample.rs"), strip_comments(text))]
}

#[test]
fn scanner_detects_deref_dyn_and_single_implementation() {
    let deref = sample("impl std::ops::Deref for A {}\nimpl DerefMut for A {}");
    assert_eq!(deref_impls(&deref).len(), 2);
    assert_eq!(find_word(&sample("let x: Box<dyn Foo>;"), "dyn").len(), 1);
    assert!(find_word(&sample("// dyn は書かない\nlet dynamic = 1;"), "dyn").is_empty());

    let one = sample("trait Port {}\nimpl Port for Real {}");
    assert_eq!(single_implementation_traits(&one).get("Port"), Some(&1));
    let two = sample("trait Port {}\nimpl Port for Real {}\nimpl Port for Fake {}");
    assert!(single_implementation_traits(&two).is_empty());
}
