//! コマンド行（argv）の解釈。argv を arguments.schema.json の形の JSON にして検証し、コマンドにする。
//!
//! サブコマンド ・ フラグの名前 ・ 必須 ・ 繰り返せるものは、arguments.schema.json が決める。
//! ここは argv を JSON の値に直すだけで、形の検査は検証器（schemacheck）が引数のスキーマで行う。
//! 形の誤りは `arguments_invalid` の Failure で、違反した値の位置（instance location）を持つ。

use semantic_agent_schema_application::ports::Validator;
use semantic_agent_schema_application::{Call, Surface};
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
    Validate {
        paths: Vec<Path>,
        schemas: Vec<Path>,
    },
    Judge {
        path: Path,
        schemas: Vec<Path>,
        judgments: ValueSource,
    },
    Render {
        paths: Vec<Path>,
        schemas: Vec<Path>,
        design_system: Path,
        out: Path,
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
}

/// フラグの名前 ・ JSON のキー ・ 値の種類。
const FLAGS: [(&str, &str, Kind); 11] = [
    ("schemas", "schemas", Kind::Repeat),
    ("schema", "schema", Kind::Text),
    ("json", "json", Kind::Text),
    ("reason", "reason", Kind::Text),
    ("patch", "patch", Kind::Text),
    ("judgments", "judgments", Kind::Text),
    ("operation", "operation", Kind::Text),
    ("limit", "limit", Kind::Number),
    ("design-system", "designSystem", Kind::Text),
    ("out", "out", Kind::Text),
    ("location", "location", Kind::Repeat),
];

const PROGRAM: &str = "semantic-agent-schema";
const COMMANDS: [&str; 9] = [
    "describe", "create", "update", "validate", "judge", "render", "history", "improve", "review",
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
    let head = head_line(argv.first().map(String::as_str), Surface::Cli);
    let fail = |failure: Failure| {
        Box::new(ParseError {
            failure,
            next: head.clone(),
        })
    };
    let mut args = Map::new();
    let Some((command, rest)) = argv.split_first() else {
        return Err(fail(invalid("", "コマンドが無い".to_owned())));
    };
    args.insert("command".to_owned(), json!(command));
    let paths = collect(&mut args, rest).map_err(fail)?;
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
    let head = head_line(args.get("command").and_then(Value::as_str), surface);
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
fn head_line(command: Option<&str>, surface: Surface) -> String {
    match COMMANDS.iter().find(|known| Some(**known) == command) {
        Some(command) => Call::new(command).free("<直した引数>").render(surface),
        None => format!("{PROGRAM} --help"),
    }
}

/// フラグを `args` に入れ、位置引数（path）の並びを返す。
fn collect(args: &mut Map<String, Value>, tokens: &[String]) -> Result<Vec<String>, Failure> {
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
            return Err(invalid(
                &format!("/{}", camel(name)),
                format!("--{name} は、知らないフラグである"),
            ));
        };
        let location = format!("/{key}");
        let value = match inline {
            Some(value) => value,
            None => {
                let Some(value) = tokens.get(at) else {
                    return Err(invalid(&location, format!("--{name} に値が無い")));
                };
                at += 1;
                value.clone()
            }
        };
        insert(args, key, kind, value);
    }
    Ok(paths)
}

fn insert(args: &mut Map<String, Value>, key: &str, kind: &Kind, value: String) {
    match kind {
        Kind::Text => {
            args.insert(key.to_owned(), json!(value));
        }
        Kind::Number => {
            let number = value.parse::<i64>().map_or(json!(value), |n| json!(n));
            args.insert(key.to_owned(), number);
        }
        Kind::Repeat => {
            let list = args.entry(key.to_owned()).or_insert_with(|| json!([]));
            if let Some(list) = list.as_array_mut() {
                list.push(json!(value));
            }
        }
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
    let has = |key: &str| args.contains_key(key);
    let schemas = paths_of(args, "schemas")?;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    let command = match text(args, "command").as_str() {
        "create" => Command::Create {
            path: first_path(args)?,
            schemas,
            json: ValueSource::of(&text(args, "json")),
            reason: text(args, "reason"),
        },
        "update" => Command::Update {
            path: first_path(args)?,
            schemas,
            patch: ValueSource::of(&text(args, "patch")),
        },
        "describe" => Command::Describe {
            path: first_path(args)?,
            schemas,
            schema_id: text(args, "schema"),
        },
        "improve" => Command::Improve {
            schemas,
            schema_id: text(args, "schema"),
        },
        "judge" => Command::Judge {
            path: first_path(args)?,
            schemas,
            judgments: ValueSource::of(&text(args, "judgments")),
        },
        "validate" => Command::Validate {
            paths: paths_of(args, "paths")?,
            schemas,
        },
        "review" => Command::Review {
            paths: paths_of(args, "paths")?,
            schemas,
            design_system: Path::new(&text(args, "designSystem"))?,
            out: Path::new(&text(args, "out"))?,
        },
        "history" => Command::History {
            paths: paths_of(args, "paths")?,
            locations: texts(args, "location")
                .iter()
                .map(|text| Pointer::new(text))
                .collect::<Result<Vec<Pointer>, Failure>>()?,
            limit,
            operation: has("operation").then(|| text(args, "operation")),
        },
        "render" => Command::Render {
            paths: paths_of(args, "paths")?,
            schemas,
            design_system: Path::new(&text(args, "designSystem"))?,
            out: Path::new(&text(args, "out"))?,
        },
        other => {
            return Err(invalid(
                "/command",
                format!("{other} は、知らないコマンドである"),
            ));
        }
    };
    Ok(command)
}
