//! published-language/ のスキーマ一式を、実行ファイルへ埋め込むコードにして OUT_DIR へ書く。
//! 外部 crate を使わない。スキーマのルートの `$id` は、2 空白の字下げの行 `  "$id": "..."` から読む。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const SUFFIX: &str = ".schema.json";
const ID_MARKER: &str = "\n  \"$id\": \"";

fn root_id(text: &str, file: &str) -> String {
    let start = text
        .find(ID_MARKER)
        .unwrap_or_else(|| panic!("{file}: ルートの $id の行が無い"))
        + ID_MARKER.len();
    let length = text[start..]
        .find('"')
        .unwrap_or_else(|| panic!("{file}: $id の閉じ引用符が無い"));
    text[start..start + length].to_owned()
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = manifest.join("../../published-language");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|file| file.ends_with(SUFFIX))
        .collect();
    names.sort();

    let mut code = String::from("pub(crate) const SCHEMAS: &[(&str, &str, &str)] = &[\n");
    for file in &names {
        let path = dir.join(file).canonicalize().unwrap();
        println!("cargo:rerun-if-changed={}", path.display());
        let text = fs::read_to_string(&path).unwrap();
        let name = file.trim_end_matches(SUFFIX);
        let id = root_id(&text, file);
        code.push_str(&format!(
            "    ({name:?}, {id:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    code.push_str("];\n");
    for file in ["error-codes.json", "ids.json"] {
        let path = dir.join(file).canonicalize().unwrap();
        println!("cargo:rerun-if-changed={}", path.display());
        let constant = file
            .trim_end_matches(".json")
            .to_uppercase()
            .replace('-', "_");
        code.push_str(&format!(
            "pub(crate) const {constant}: &str = include_str!({:?});\n",
            path.display().to_string()
        ));
    }
    write(&PathBuf::from(env::var("OUT_DIR").unwrap()), &code);
}

fn write(out_dir: &Path, code: &str) {
    fs::write(out_dir.join("published_language.rs"), code).unwrap();
}
