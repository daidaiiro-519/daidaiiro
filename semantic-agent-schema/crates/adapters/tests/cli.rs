//! コマンド行の解釈（inbound/cli）の試験。argv を arguments のスキーマに照らし、形の誤りは
//! `arguments_invalid`（違反した値の位置つき）で返すことを確かめる。
//! 検査の関数は、問題の一覧を返す。試験の本体は `assert_eq!(問題の一覧, 空)` の形にする。

use semantic_agent_schema_adapters::inbound::cli::{Command, Invocation, ValueSource, parse};
use semantic_agent_schema_application::Surface;
use semantic_agent_schema_domain::{ErrorCode, Path};

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn path(value: &str) -> Path {
    Path::new(value).unwrap()
}

/// 解釈できなかったときの（code, 位置, next）。解釈できたら `None`。
fn rejected(words: &[&str]) -> Option<(ErrorCode, Option<String>, String)> {
    parse(&argv(words)).err().map(|error| {
        (
            error.failure.code(),
            error
                .failure
                .instance_location()
                .map(|location| location.as_str().to_owned()),
            error.next,
        )
    })
}

fn run(words: &[&str]) -> Command {
    match parse(&argv(words)) {
        Ok(Invocation::Run(command)) => command,
        other => panic!("コマンドとして解釈できない: {other:?}"),
    }
}

/// 期待と実際が違う行の説明。
fn mismatches(cases: &[(&str, &[&str], &str, Option<&str>)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(name, words, next, location)| {
            let actual = rejected(words);
            let expected = Some((
                ErrorCode::ArgumentsInvalid,
                location.map(str::to_owned),
                (*next).to_owned(),
            ));
            (actual != expected).then(|| format!("{name}: {actual:?}"))
        })
        .collect()
}

#[test]
fn 引数の形の誤りは_違反した値の位置つきの_arguments_invalid_になる() {
    let cases: [(&str, &[&str], &str, Option<&str>); 9] = [
        (
            "path が2つ",
            &[
                "create",
                "a.json",
                "b.json",
                "--schemas",
                "s",
                "--json",
                "{}",
                "--reason",
                "r",
            ],
            "semantic-agent-schema create <直した引数>",
            Some("/paths"),
        ),
        (
            "path が working tree の外",
            &[
                "create",
                "../a.json",
                "--schemas",
                "s",
                "--json",
                "{}",
                "--reason",
                "r",
            ],
            "semantic-agent-schema create <直した引数>",
            Some("/paths/0"),
        ),
        (
            "create に --reason が無い",
            &["create", "a.json", "--schemas", "s", "--json", "{}"],
            "semantic-agent-schema create <直した引数>",
            Some(""),
        ),
        (
            "create の --reason が空",
            &[
                "create",
                "a.json",
                "--schemas",
                "s",
                "--json",
                "{}",
                "--reason",
                "",
            ],
            "semantic-agent-schema create <直した引数>",
            Some("/reason"),
        ),
        (
            "知らないフラグ",
            &[
                "update",
                "a.json",
                "--schemas",
                "s",
                "--patch",
                "[]",
                "--range",
                "a.json",
            ],
            "semantic-agent-schema update <直した引数>",
            Some("/range"),
        ),
        (
            "知らないコマンド",
            &["inspect", "a.json", "--schemas", "s"],
            "semantic-agent-schema --help",
            Some("/command"),
        ),
        (
            "validate に --judgments",
            &["validate", "a.json", "--schemas", "s", "--judgments", "{}"],
            "semantic-agent-schema validate <直した引数>",
            Some(""),
        ),
        (
            "history の --limit が 0",
            &["history", "--limit", "0"],
            "semantic-agent-schema history <直した引数>",
            Some("/limit"),
        ),
        (
            "validate に --schemas が無い",
            &["validate", "a.json"],
            "semantic-agent-schema validate <直した引数>",
            Some(""),
        ),
    ];
    assert_eq!(mismatches(&cases), Vec::<String>::new());
}

#[test]
fn 外したコマンドを打つと_arguments_invalid_で_help_を次に返す() {
    let cases: [&[&str]; 4] = [
        &["search", "a.json"],
        &["log", "--limit", "2"],
        &[
            "semantic",
            "create",
            "a.json",
            "--schemas",
            "s",
            "--schema",
            "urn:x:y:v1",
        ],
        &["semantic", "validate", "a.json", "--schemas", "s"],
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter(|words| {
            rejected(words)
                != Some((
                    ErrorCode::ArgumentsInvalid,
                    Some("/command".to_owned()),
                    "semantic-agent-schema --help".to_owned(),
                ))
        })
        .map(|words| words.join(" "))
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn schemas_は繰り返して集める() {
    let command = run(&["validate", "a.json", "--schemas", "x", "--schemas", "y/z"]);
    assert_eq!(
        command,
        Command::Validate {
            paths: vec![path("a.json")],
            schemas: vec![path("x"), path("y/z")],
        }
    );
}

#[test]
fn ハイフンは_標準入力から読む印になる() {
    let command = run(&["update", "a.json", "--schemas", "s", "--patch", "-"]);
    assert_eq!(
        command,
        Command::Update {
            path: path("a.json"),
            schemas: vec![path("s")],
            patch: ValueSource::Stdin,
        }
    );
}

#[test]
fn judge_は_judgments_を持つ() {
    let command = run(&["judge", "a.json", "--schemas", "s", "--judgments", "{}"]);
    assert_eq!(
        command,
        Command::Judge {
            path: path("a.json"),
            schemas: vec![path("s")],
            judgments: ValueSource::Inline("{}".to_owned()),
        }
    );
}

#[test]
fn describe_は_schema_を持つ() {
    let command = run(&[
        "describe",
        "a.json",
        "--schemas",
        "s",
        "--schema",
        "urn:x:y:v1",
    ]);
    assert_eq!(
        command,
        Command::Describe {
            path: path("a.json"),
            schemas: vec![path("s")],
            schema_id: "urn:x:y:v1".to_owned(),
        }
    );
}

#[test]
fn improve_は_schema_と_schemas_を持ち_path_を持たない() {
    let command = run(&["improve", "--schemas", "s", "--schema", "urn:x:y:v1"]);
    assert_eq!(
        command,
        Command::Improve {
            schemas: vec![path("s")],
            schema_id: "urn:x:y:v1".to_owned(),
        }
    );
}

#[test]
fn history_は_件数と位置と1件の指定を読む() {
    let list = run(&["history", "a.json", "--limit", "2", "--location", "/title"]);
    let one = run(&["history", "--operation", "update:2"]);
    assert_eq!(
        (list, one),
        (
            Command::History {
                paths: vec![path("a.json")],
                locations: vec![semantic_agent_schema_domain::Pointer::new("/title").unwrap()],
                limit: Some(2),
                operation: None,
            },
            Command::History {
                paths: Vec::new(),
                locations: Vec::new(),
                limit: None,
                operation: Some("update:2".to_owned()),
            }
        )
    );
}

#[test]
fn help_は_コマンド名で絞る() {
    let all = parse(&argv(&["--help"]));
    let one = parse(&argv(&["describe", "--help"]));
    let short = parse(&argv(&["render", "-h"]));
    assert_eq!(
        (all, one, short),
        (
            Ok(Invocation::Help(String::new())),
            Ok(Invocation::Help("describe".to_owned())),
            Ok(Invocation::Help("render".to_owned())),
        )
    );
}

#[test]
fn 次のコマンド行は_実行したコマンドと失敗の_code_から組む() {
    use semantic_agent_schema_domain::Failure;
    let command = run(&[
        "create",
        "a.json",
        "--schemas",
        "s",
        "--schemas",
        "t",
        "--json",
        "{}",
        "--reason",
        "メモを作る",
    ]);
    let failure = Failure::new(
        ErrorCode::FileExists,
        "a.json",
        "在る".to_owned(),
        "別の path",
    );
    assert_eq!(
        command.next(Surface::Cli, &failure),
        "semantic-agent-schema update a.json --schemas s --schemas t --patch '<JSON Patch>'"
    );
}

#[test]
fn create_は_reason_を持つ() {
    let command = run(&[
        "create",
        "a.json",
        "--schemas",
        "s",
        "--json",
        "{}",
        "--reason",
        "メモを作る",
    ]);
    assert_eq!(
        command,
        Command::Create {
            path: path("a.json"),
            schemas: vec![path("s")],
            json: ValueSource::Inline("{}".to_owned()),
            reason: "メモを作る".to_owned(),
        }
    );
}
