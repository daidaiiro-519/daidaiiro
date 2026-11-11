//! コマンド行（argv）の解釈。argv を arguments.schema.json の形の JSON にして検証し、コマンドにする。
//!
//! サブコマンド ・ フラグの名前 ・ 必須 ・ 繰り返せるものは、arguments.schema.json が決める。
//! ここは argv を JSON の値に直すだけで、形の検査は検証器（schemacheck）が引数のスキーマで行う。
//! 形の誤りは `arguments_invalid` の Failure で、違反した値の位置（instance location）を持つ。

use semantic_agent_schema_application::ports::Validator;
use semantic_agent_schema_application::{Arg, Call, Surface};
use semantic_agent_schema_domain::{Document, ErrorCode, Failure, Path, Pointer, Violation, ids};
use serde_json::{Map, Value, json};

use crate::outbound::schemacheck::SchemaCheck;

/// 値の渡し方。`-` なら標準入力から読む。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueSource {
    Inline(String),
    Stdin,
}

impl ValueSource {
    fn of(text: &str) -> Self {
        if text == "-" {
            Self::Stdin
        } else {
            Self::Inline(text.to_owned())
        }
    }
}

/// 解釈したコマンド。
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Create {
        path: Path,
        schemas: Vec<Path>,
        json: ValueSource,
        reason: String,
    },
    SemanticCreate {
        path: Path,
        schemas: Vec<Path>,
        schema_id: String,
    },
    Describe {
        path: Path,
        schemas: Vec<Path>,
        schema_id: String,
    },
    Improve {
        schemas: Vec<Path>,
        schema_id: String,
    },
    Update {
        path: Path,
        schemas: Vec<Path>,
        patch: ValueSource,
    },
    SemanticUpdate {
        path: Path,
        schemas: Vec<Path>,
    },
    Validate {
        paths: Vec<Path>,
        schemas: Vec<Path>,
    },
    Judge {
        path: Path,
        schemas: Vec<Path>,
        judgments: ValueSource,
    },
    SemanticValidate {
        path: Path,
        schemas: Vec<Path>,
    },
    Search {
        paths: Vec<Path>,
        conditions: Vec<(Pointer, Value)>,
    },
    ReceiveMatches {
        paths: Vec<Path>,
        matches: ValueSource,
    },
    SemanticSearch {
        paths: Vec<Path>,
        question: String,
    },
    Render {
        paths: Vec<Path>,
        schemas: Vec<Path>,
        design_system: Path,
        out: Path,
    },
    Log {
        paths: Vec<Path>,
        limit: Option<usize>,
        operation: Option<String>,
    },
    History {
        paths: Vec<Path>,
        locations: Vec<Pointer>,
        limit: Option<usize>,
        operation: Option<String>,
    },
    Review {
        paths: Vec<Path>,
        schemas: Vec<Path>,
        design_system: Path,
        out: Path,
    },
}

/// 解釈の結果。
#[derive(Debug, Clone, PartialEq)]
pub enum Invocation {
    /// コマンドと引数の一覧を返す。値は、絞り込みのコマンド名（空ならすべて）。
    Help(String),
    /// 実行ファイルの名前と版を返す。
    Version,
    Run(Command),
}

/// 解釈できなかった。失敗と、次に実行するコマンド行。
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub failure: Failure,
    pub next: String,
}

enum Kind {
    Text,
    Repeat,
    Number,
    Condition,
}

/// フラグの名前 ・ JSON のキー ・ 値の種類。
const FLAGS: [(&str, &str, Kind); 14] = [
    ("schemas", "schemas", Kind::Repeat),
    ("schema", "schema", Kind::Text),
    ("json", "json", Kind::Text),
    ("reason", "reason", Kind::Text),
    ("patch", "patch", Kind::Text),
    ("judgments", "judgments", Kind::Text),
    ("matches", "matches", Kind::Text),
    ("question", "question", Kind::Text),
    ("operation", "operation", Kind::Text),
    ("limit", "limit", Kind::Number),
    ("where", "where", Kind::Condition),
    ("design-system", "designSystem", Kind::Text),
    ("out", "out", Kind::Text),
    ("location", "location", Kind::Repeat),
];

const PROGRAM: &str = "semantic-agent-schema";
const COMMANDS: [&str; 11] = [
    "create", "describe", "improve", "update", "validate", "judge", "search", "render", "log",
    "history", "review",
];

fn invalid(location: &str, message: String) -> Failure {
    let failure = Failure::new(
        ErrorCode::ArgumentsInvalid,
        "",
        message,
        "arguments のスキーマに合うように引数を直して、同じコマンドをもう一度実行する",
    );
    match Pointer::new(location) {
        Ok(pointer) => failure.with_instance_location(pointer),
        Err(_) => failure,
    }
}

/// argv（プログラム名を含まない）を解釈する。
pub fn parse(argv: &[String]) -> Result<Invocation, Box<ParseError>> {
    if let Some(at) = argv.iter().position(|a| a == "--help" || a == "-h") {
        return Ok(Invocation::Help(argv[..at].join(" ")));
    }
    if argv.iter().any(|a| a == "--version" || a == "-V") {
        return Ok(Invocation::Version);
    }
    let (semantic, rest) = match argv.split_first() {
        Some((first, rest)) if first == "semantic" => (true, rest),
        _ => (false, argv),
    };
    let head = head_line(semantic, rest.first().map(String::as_str), Surface::Cli);
    let fail = |failure: Failure| {
        Box::new(ParseError {
            failure,
            next: head.clone(),
        })
    };
    let mut args = Map::new();
    if semantic {
        args.insert("semantic".to_owned(), json!(true));
    }
    let Some((command, rest)) = rest.split_first() else {
        return Err(fail(invalid("", "コマンドが無い".to_owned())));
    };
    args.insert("command".to_owned(), json!(command));
    let paths = collect(&mut args, rest).map_err(|boxed| {
        let (failure, seen) = *boxed;
        if failure.code() == ErrorCode::InvalidJson {
            let next = Call::new("search")
                .paths(seen.iter().map(Arg::literal))
                .flag("where", Arg::hole("<JSON Pointer>=<JSON の値>"))
                .render(Surface::Cli);
            Box::new(ParseError { failure, next })
        } else {
            fail(failure)
        }
    })?;
    if !paths.is_empty() {
        args.insert("paths".to_owned(), json!(paths));
    }
    command_from_arguments(&args, Surface::Cli).map(Invocation::Run)
}

/// 引数の JSON（arguments.schema.json の形）を、同じ検査に通してコマンドにする。
/// 入口ごとの引数の解釈（コマンド行の argv ・ MCP のツールの引数）は、この形の JSON まで済ませてから渡す。
/// 検査に落ちたときの次にすることは、`surface` の書き方にする。
pub fn command_from_arguments(
    args: &Map<String, Value>,
    surface: Surface,
) -> Result<Command, Box<ParseError>> {
    let head = head_line(
        args.contains_key("semantic"),
        args.get("command").and_then(Value::as_str),
        surface,
    );
    let fail = |failure: Failure| {
        Box::new(ParseError {
            failure,
            next: head.clone(),
        })
    };
    verify(args).map_err(fail)?;
    build(args).map_err(fail)
}

/// 解釈できないときの次にすること。直した引数で、同じコマンドをもう一度実行する。
fn head_line(semantic: bool, command: Option<&str>, surface: Surface) -> String {
    match command {
        Some(command) if COMMANDS.contains(&command) => {
            let mut call =
                Call::new(COMMANDS[COMMANDS.iter().position(|c| *c == command).unwrap_or(0)])
                    .free("<直した引数>");
            if semantic {
                call = call.semantic();
            }
            call.render(surface)
        }
        _ => format!("{PROGRAM} --help"),
    }
}

/// フラグを `args` に入れ、位置引数（path）の並びを返す。
fn collect(
    args: &mut Map<String, Value>,
    tokens: &[String],
) -> Result<Vec<String>, Box<(Failure, Vec<String>)>> {
    let mut paths = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let token = &tokens[at];
        at += 1;
        let Some(flag) = token.strip_prefix("--").filter(|flag| !flag.is_empty()) else {
            paths.push(token.clone());
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        let Some((_, key, kind)) = FLAGS.iter().find(|(flag_name, _, _)| *flag_name == name) else {
            return Err(Box::new((
                invalid(
                    &format!("/{}", camel(name)),
                    format!("--{name} は、知らないフラグである"),
                ),
                paths,
            )));
        };
        let location = format!("/{key}");
        let value = match inline {
            Some(value) => value,
            None => {
                let Some(value) = tokens.get(at) else {
                    return Err(Box::new((
                        invalid(&location, format!("--{name} に値が無い")),
                        paths,
                    )));
                };
                at += 1;
                value.clone()
            }
        };
        if let Err(failure) = insert(args, key, kind, value) {
            return Err(Box::new((failure, paths)));
        }
    }
    Ok(paths)
}

fn insert(
    args: &mut Map<String, Value>,
    key: &str,
    kind: &Kind,
    value: String,
) -> Result<(), Failure> {
    match kind {
        Kind::Text => {
            args.insert(key.to_owned(), json!(value));
        }
        Kind::Number => {
            let number = value.parse::<i64>().map_or(json!(value), |n| json!(n));
            args.insert(key.to_owned(), number);
        }
        Kind::Repeat => push(args, key, json!(value)),
        Kind::Condition => {
            let index = args.get(key).and_then(Value::as_array).map_or(0, Vec::len);
            let Some((pointer, text)) = value.split_once('=') else {
                return Err(invalid(
                    &format!("/{key}/{index}"),
                    format!("--where の {value} が <JSON Pointer>=<JSON> の形でない"),
                ));
            };
            let parsed: Value = serde_json::from_str(text).map_err(|error| {
                Failure::new(
                    ErrorCode::InvalidJson,
                    "",
                    format!("--where の値 {text} が JSON として読めない（{error}）"),
                    "--where の = の右を JSON の値（文字列は \"\" で囲む）にして、同じコマンドをもう一度実行する",
                )
            })?;
            push(args, key, json!({"pointer": pointer, "value": parsed}));
        }
    }
    Ok(())
}

fn push(args: &mut Map<String, Value>, key: &str, item: Value) {
    let list = args.entry(key.to_owned()).or_insert_with(|| json!([]));
    if let Some(list) = list.as_array_mut() {
        list.push(item);
    }
}

/// `design-system` を `designSystem` にする。
fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in name.chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// 引数の JSON を arguments のスキーマで検査する。
fn verify(args: &Map<String, Value>) -> Result<(), Failure> {
    let schemas = SchemaCheck::new(Vec::new())?;
    let bytes = Value::Object(args.clone()).to_string().into_bytes();
    let document = Document::new(Path::new("arguments.json")?, bytes);
    let violations = schemas.check(ids::ARGUMENTS, &document)?;
    match chosen(&violations) {
        Some(violation) => Err(Failure::new(
            ErrorCode::ArgumentsInvalid,
            "",
            format!(
                "引数の {} が {} に違反している：{}",
                violation.instance_location(),
                violation.keyword_location(),
                violation.message()
            ),
            "arguments のスキーマに合うように引数を直して、同じコマンドをもう一度実行する",
        )
        .with_instance_location(violation.instance_location().clone())
        .with_keyword_location(violation.keyword_location().to_owned())),
        None => Ok(()),
    }
}

/// コマンドごとの定義（`#/$defs/…`）への違反を先に選ぶ。無ければ最初の違反。
fn chosen(violations: &[Violation]) -> Option<&Violation> {
    violations
        .iter()
        .find(|violation| violation.keyword_location().contains("#/$defs/"))
        .or_else(|| violations.first())
}

fn texts(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn paths_of(args: &Map<String, Value>, key: &str) -> Result<Vec<Path>, Failure> {
    texts(args, key)
        .iter()
        .map(|text| Path::new(text))
        .collect()
}

fn text(args: &Map<String, Value>, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn first_path(args: &Map<String, Value>) -> Result<Path, Failure> {
    paths_of(args, "paths")?
        .into_iter()
        .next()
        .ok_or_else(|| invalid("/paths", "path が無い".to_owned()))
}

/// 検査を通った引数の JSON から、コマンドを組む。
fn build(args: &Map<String, Value>) -> Result<Command, Failure> {
    let semantic = args.contains_key("semantic");
    let has = |key: &str| args.contains_key(key);
    let schemas = paths_of(args, "schemas")?;
    let command = match (semantic, text(args, "command").as_str()) {
        (true, "create") => Command::SemanticCreate {
            path: first_path(args)?,
            schemas,
            schema_id: text(args, "schema"),
        },
        (false, "create") => Command::Create {
            path: first_path(args)?,
            schemas,
            json: ValueSource::of(&text(args, "json")),
            reason: text(args, "reason"),
        },
        (true, "update") => Command::SemanticUpdate {
            path: first_path(args)?,
            schemas,
        },
        (false, "update") => Command::Update {
            path: first_path(args)?,
            schemas,
            patch: ValueSource::of(&text(args, "patch")),
        },
        (true, "validate") => Command::SemanticValidate {
            path: first_path(args)?,
            schemas,
        },
        (false, "describe") => Command::Describe {
            path: first_path(args)?,
            schemas,
            schema_id: text(args, "schema"),
        },
        (false, "improve") => Command::Improve {
            schemas,
            schema_id: text(args, "schema"),
        },
        (false, "judge") => Command::Judge {
            path: first_path(args)?,
            schemas,
            judgments: ValueSource::of(&text(args, "judgments")),
        },
        (false, "validate") if has("judgments") => Command::Judge {
            path: first_path(args)?,
            schemas,
            judgments: ValueSource::of(&text(args, "judgments")),
        },
        (false, "validate") => Command::Validate {
            paths: paths_of(args, "paths")?,
            schemas,
        },
        (true, "search") => Command::SemanticSearch {
            paths: paths_of(args, "paths")?,
            question: text(args, "question"),
        },
        (false, "search") if has("matches") => Command::ReceiveMatches {
            paths: paths_of(args, "paths")?,
            matches: ValueSource::of(&text(args, "matches")),
        },
        (false, "search") => Command::Search {
            paths: paths_of(args, "paths")?,
            conditions: conditions(args)?,
        },
        (_, "review") => Command::Review {
            paths: paths_of(args, "paths")?,
            schemas,
            design_system: Path::new(&text(args, "designSystem"))?,
            out: Path::new(&text(args, "out"))?,
        },
        (_, "history") => Command::History {
            paths: paths_of(args, "paths")?,
            locations: texts(args, "location")
                .iter()
                .map(|text| Pointer::new(text))
                .collect::<Result<Vec<Pointer>, Failure>>()?,
            limit: args
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok()),
            operation: has("operation").then(|| text(args, "operation")),
        },
        (_, "render") => Command::Render {
            paths: paths_of(args, "paths")?,
            schemas,
            design_system: Path::new(&text(args, "designSystem"))?,
            out: Path::new(&text(args, "out"))?,
        },
        (_, "log") => Command::Log {
            paths: paths_of(args, "paths")?,
            limit: args
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok()),
            operation: has("operation").then(|| text(args, "operation")),
        },
        (_, other) => {
            return Err(invalid(
                "/command",
                format!("{other} は、知らないコマンドである"),
            ));
        }
    };
    Ok(command)
}

fn conditions(args: &Map<String, Value>) -> Result<Vec<(Pointer, Value)>, Failure> {
    args.get("where")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let pointer = Pointer::new(item["pointer"].as_str().unwrap_or_default())?;
                    Ok((pointer, item["value"].clone()))
                })
                .collect()
        })
        .unwrap_or_else(|| Ok(Vec::new()))
}
