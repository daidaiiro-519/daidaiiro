//! 結合。実物の部品を application の関数に渡す所は、ここだけにする。
//!
//! working tree の根と git の共通ディレクトリを `git rev-parse` で求め、操作の記録のファイルを
//! 共通ディレクトリの下（`semantic-agent-schema/records.sqlite`）に置く。worktree をまたいで記録を共有する。
//! 記録を使わないコマンド（help ・ search など）は、記録のファイルを作らない。

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path as FsPath, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;

use semantic_agent_schema_application::ports::{Documents, Validator};
use semantic_agent_schema_application::{
    Call, CreateInput, Event, HistoryQuery, ImproveInput, JudgmentResponse, LogQuery, NextCommands,
    RenderInput, SearchCondition, SearchResponse, SemanticValidateInput, UpdateInput,
    ValidateInput, create, describe, generation_requested, history, improve, log,
    machine_violations, receive_matches, render, review, search_by_conditions, search_requested,
    semantic_validate, update, update_requested, validate,
};
use semantic_agent_schema_domain::{
    Document, ErrorCode, Failure, OperationId, Path, Reason, Violation, ids,
};

pub use semantic_agent_schema_application::Surface;

use crate::budget::{self, Budget};
use crate::inbound::cli::{self, Command, Invocation, ValueSource};
use crate::inbound::help::{help_event, version_event};
use crate::outbound::clock::SystemClock;
use crate::outbound::documents::FsDocuments;
use crate::outbound::git::GitCommits;
pub use crate::outbound::git::{Workspace, locate};
use crate::outbound::html_templates::HtmlTemplates;
use crate::outbound::patcher::JsonPatcher;
use crate::outbound::prompt_texts::MarkdownTexts;
use crate::outbound::recordstore::RecordStore;
use crate::outbound::schemacheck::SchemaCheck;
use crate::outbound::write_lock::FileWriteLock;
use crate::output::Output;
use crate::rejection::rejection_for;

/// コマンドを終えた理由（成功以外）。
enum Stop {
    /// 失敗。rejected にして書く。
    Rejected(Failure),
    /// 失敗を複数見つけた。1 件ずつ rejected にして書く。
    RejectedAll(Vec<Failure>),
    /// rejected をすでに書いた。
    Reported,
    /// 出力先に書けない。
    Output,
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        Self::Rejected(failure)
    }
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Self {
        Self::Output
    }
}

/// プロセスの入口。argv ・ 作業ディレクトリ ・ 標準入力 ・ 標準出力を実物にして `run` を呼ぶ。
pub fn run_process() -> ExitCode {
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let Ok(cwd) = std::env::current_dir() else {
        return ExitCode::from(2);
    };
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut output = Output::new(stdout.lock());
    let code = run(&argv, &cwd, &mut stdin.lock(), &mut output);
    ExitCode::from(code)
}

/// コマンドを実行し、終了コードを返す。0 は正常、1 は rejected を書いた、2 は使えない状態（出力先に書けない ・ 未実装）。
pub fn run<R: Read, W: Write>(
    argv: &[String],
    cwd: &FsPath,
    stdin: &mut R,
    output: &mut Output<W>,
) -> u8 {
    match cli::parse(argv) {
        Err(error) => finish(output, Err(Stop::Rejected(error.failure)), &error.next),
        Ok(Invocation::Help(filter)) => {
            let written = output.line(&help_event(&filter));
            finish(output, written.map_err(Stop::from), "")
        }
        Ok(Invocation::Version) => {
            let written = output.line(&version_event());
            finish(output, written.map_err(Stop::from), "")
        }
        Ok(Invocation::Run(command)) => run_command(&command, Surface::Cli, cwd, stdin, output),
    }
}

/// 引数の JSON（arguments.schema.json の形）を、コマンド行と同じ検査に通して実行し、終了コードを返す。
/// 検査に落ちたら、コマンド行と同じ rejected を書く（次にすることは `surface` の書き方）。
pub fn run_arguments<R: Read, W: Write>(
    arguments: &serde_json::Map<String, serde_json::Value>,
    surface: Surface,
    cwd: &FsPath,
    stdin: &mut R,
    output: &mut Output<W>,
) -> u8 {
    match cli::command_from_arguments(arguments, surface) {
        Err(error) => finish(output, Err(Stop::Rejected(error.failure)), &error.next),
        Ok(command) => run_command(&command, surface, cwd, stdin, output),
    }
}

/// 解釈済みのコマンドを実行し、終了コードを返す。入口（`surface`）が、次にすることの書き方を決める。
/// 入口ごとの引数の解釈（コマンド行の argv ・ MCP のツールの引数）は、呼び出し側が済ませてから渡す。
pub fn run_command<R: Read, W: Write>(
    command: &Command,
    surface: Surface,
    cwd: &FsPath,
    stdin: &mut R,
    output: &mut Output<W>,
) -> u8 {
    match execute(command, surface, cwd, stdin, output) {
        Err(Stop::Rejected(failure)) => {
            let next = command.next(surface, &failure);
            finish(output, Err(Stop::Rejected(failure)), &next)
        }
        Err(Stop::RejectedAll(failures)) => reject_all(output, command, surface, failures),
        other => finish(output, other, ""),
    }
}

fn finish<W: Write>(output: &mut Output<W>, result: Result<(), Stop>, next: &str) -> u8 {
    match result {
        Ok(()) => 0,
        Err(Stop::Reported) => 1,
        Err(Stop::Output) => 2,
        // 複数の失敗は、呼び出し側が `reject_all` で 1 件ずつ書く
        Err(Stop::RejectedAll(_)) => 1,
        Err(Stop::Rejected(failure)) => {
            let event = Event::Rejected(rejection_for(failure, next.to_owned())).to_json();
            match output.line(&event) {
                Ok(()) => 1,
                Err(_) => 2,
            }
        }
    }
}

/// 失敗を、1 件ずつ rejected にして書く。1 件も書けなければ 2、書けたら 1。
fn reject_all<W: Write>(
    output: &mut Output<W>,
    command: &Command,
    surface: Surface,
    failures: Vec<Failure>,
) -> u8 {
    let written = failures.into_iter().try_for_each(|failure| {
        let next = command.next(surface, &failure);
        let event = Event::Rejected(rejection_for(failure, next)).to_json();
        output.line(&event)
    });
    match written {
        Ok(()) => 1,
        Err(_) => 2,
    }
}

fn open_records(workspace: &Workspace) -> Result<RecordStore, Failure> {
    if let Some(parent) = workspace.records_file.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            Failure::new(
                ErrorCode::RecordUnavailable,
                "",
                format!("操作の記録を置くディレクトリを作れない（{error}）"),
                "操作の記録を開けない。git の共通ディレクトリの書き込み権限を確かめる",
            )
        })?;
    }
    RecordStore::open(&workspace.records_file)
}

fn schemas_of(workspace: &Workspace, directories: &[Path]) -> Result<SchemaCheck, Failure> {
    let resolved: Vec<PathBuf> = directories
        .iter()
        .map(|directory| join_under(&workspace.root, directory))
        .collect();
    let refs: Vec<&FsPath> = resolved.iter().map(PathBuf::as_path).collect();
    SchemaCheck::from_directories(&refs)
}

/// 文書が従う具体スキーマ `schema_id` が、Abstract に従っているか確かめ、そのファイルの path を返す。
/// 従っていなければ、使う前に `schema_violation` で拒否する（その Concrete に従う操作に共通の入口）。
/// 具体スキーマのファイルは `--schemas` のディレクトリから、`$id` が `schema_id` のものを機械的に引く。
/// Abstract など公開された言葉のスキーマや、ディレクトリに無いスキーマは、確かめず、引けなかったものとして `None` を返す。
fn concrete_of(
    workspace: &Workspace,
    check: &SchemaCheck,
    directories: &[Path],
    schema_id: &str,
) -> Result<Option<Path>, Failure> {
    for directory in directories {
        let folder = join_under(&workspace.root, directory);
        let mut files: Vec<PathBuf> = fs::read_dir(&folder)
            .map_err(|error| io_failure(&folder, &error))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        for file in files {
            let bytes = fs::read(&file).map_err(|error| io_failure(&file, &error))?;
            let value = serde_json::from_slice::<serde_json::Value>(&bytes).ok();
            let is_target = value.as_ref().is_some_and(|value| {
                value["$id"] == schema_id && value["$schema"] == ids::ABSTRACT
            });
            if !is_target {
                continue;
            }
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let label = Path::new(&format!("{directory}/{name}"))?;
            let violations = check.check(ids::ABSTRACT, &Document::new(label.clone(), bytes))?;
            return match violations.first() {
                Some(violation) => Err(Failure::schema_violation(label.as_str(), violation)),
                None => Ok(Some(label)),
            };
        }
    }
    Ok(None)
}

/// 文書の `$schema`。文書が無い ・ JSON でない ・ `$schema` が無いときは `None`。
fn schema_id_in(documents: &FsDocuments, path: &Path) -> Result<Option<String>, Failure> {
    let Some(content) = documents.read(path)? else {
        return Ok(None);
    };
    Ok(schema_id_of_bytes(&content))
}

fn schema_id_of_bytes(content: &[u8]) -> Option<String> {
    semantic_agent_schema_application::schema_id_in_json(content)
        .ok()
        .flatten()
}

/// 文書が従う Concrete を、使う前に確かめ、そのファイルの path を返す。
fn concrete_used(
    workspace: &Workspace,
    documents: &FsDocuments,
    check: &SchemaCheck,
    directories: &[Path],
    path: &Path,
) -> Result<Option<Path>, Failure> {
    match schema_id_in(documents, path)? {
        Some(schema_id) => concrete_of(workspace, check, directories, &schema_id),
        None => Ok(None),
    }
}

fn io_failure(path: &FsPath, error: &io::Error) -> Failure {
    Failure::new(
        ErrorCode::FileUnreadable,
        &path.display().to_string(),
        format!("{} を読めない（{error}）", path.display()),
        "--schemas に、読めるスキーマのディレクトリを指定する",
    )
}

fn join_under(root: &FsPath, path: &Path) -> PathBuf {
    path.as_str()
        .split('/')
        .fold(root.to_path_buf(), |resolved, element| {
            resolved.join(element)
        })
}

fn next_commands(surface: Surface, directories: &[Path]) -> NextCommands {
    NextCommands {
        schema_directories: directories.iter().map(|d| d.as_str().to_owned()).collect(),
        surface,
    }
}

/// 値を取り出す。`-` なら標準入力から読む。
fn value_of<R: Read>(source: &ValueSource, stdin: &mut R, flag: &str) -> Result<String, Failure> {
    match source {
        ValueSource::Inline(text) => Ok(text.clone()),
        ValueSource::Stdin => {
            let mut text = String::new();
            stdin.read_to_string(&mut text).map_err(|error| {
                Failure::new(
                    ErrorCode::FileUnreadable,
                    "-",
                    format!("{flag} の標準入力を読めない（{error}）"),
                    "標準入力に UTF-8 の JSON を渡して、同じコマンドをもう一度実行する",
                )
            })?;
            Ok(text)
        }
    }
}

/// 作る文書の内容を、更新が書く形（字下げ 2 ・ キーは辞書順 ・ 末尾に改行）に揃える。
/// JSON として読めない文字列はそのまま返す（作成が `invalid_json` で拒否する）。
fn normalized(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .map_or_else(|| text.to_owned(), |pretty| pretty + "\n")
}

/// 渡された JSON の文字列が、スキーマ `schema_id` に合うことを確かめる。
fn check_argument(
    schemas: &SchemaCheck,
    flag: &str,
    text: &str,
    schema_id: &str,
) -> Result<(), Failure> {
    if let Err(error) = serde_json::from_str::<serde_json::Value>(text) {
        return Err(Failure::new(
            ErrorCode::InvalidJson,
            "",
            format!("渡した {flag} は JSON として読めない（{error}）"),
            &format!(
                "渡した {flag} は JSON として読めない。JSON の文法を直して、同じコマンドをもう一度実行する"
            ),
        ));
    }
    let label = format!("渡した {flag} の JSON");
    let document = Document::new(Path::new("argument.json")?, text.as_bytes().to_vec());
    let violations = schemas.check(schema_id, &document)?;
    match violations.first() {
        Some(violation) => Err(Failure::schema_violation(&label, violation)),
        None => Ok(()),
    }
}

/// いまの内容の機械的な違反。更新の prompt が直す対象にする。文書が無い ・ `$schema` が読めないときは空
/// （その失敗は、更新の prompt が自分で返す）。
fn current_violations(
    documents: &FsDocuments,
    check: &SchemaCheck,
    path: &Path,
) -> Result<Vec<Violation>, Failure> {
    let Some(content) = documents.read(path)? else {
        return Ok(Vec::new());
    };
    match schema_id_of_bytes(&content) {
        Some(schema_id) => {
            machine_violations(check, &schema_id, &Document::new(path.clone(), content))
        }
        None => Ok(Vec::new()),
    }
}

/// イベントを書く。検証の結果（validated ・ judged）に violated が 1 つでもあれば `true`（コマンドは失敗で終わる）。
/// 判定の依頼（judgment_requested）は結果の報告ではないので、violated の件数を持っていても数えない
/// （update が成功したのに、続く依頼のせいで終了コードが 1 になるのを避ける）。
fn emit<W: Write>(output: &mut Output<W>, events: &[Event]) -> Result<bool, Stop> {
    let mut violated = false;
    for event in events {
        violated |= event.reports_violation();
        output.event(event)?;
    }
    Ok(violated)
}

/// 書いたあと、violated があれば失敗として終える。
fn finish_events(violated: Result<bool, Stop>) -> Result<(), Stop> {
    match violated? {
        true => Err(Stop::Reported),
        false => Ok(()),
    }
}

/// `--schemas` を渡すコマンドで、検査の一式を取り出す。
fn needed(check: Option<SchemaCheck>) -> Result<SchemaCheck, Failure> {
    check.ok_or_else(|| {
        Failure::new(
            ErrorCode::ArgumentsInvalid,
            "",
            "--schemas が無い".to_owned(),
            "--schemas に、Concrete を置いたディレクトリを指定する",
        )
    })
}

/// コマンドが渡す、Concrete を探すディレクトリ（`--schemas`）。渡さないコマンドは空。
fn schema_directories(command: &Command) -> &[Path] {
    match command {
        Command::Create { schemas, .. }
        | Command::SemanticCreate { schemas, .. }
        | Command::Describe { schemas, .. }
        | Command::Improve { schemas, .. }
        | Command::Update { schemas, .. }
        | Command::SemanticUpdate { schemas, .. }
        | Command::Validate { schemas, .. }
        | Command::Judge { schemas, .. }
        | Command::SemanticValidate { schemas, .. }
        | Command::Render { schemas, .. }
        | Command::Review { schemas, .. } => schemas,
        _ => &[],
    }
}

/// 作る文書の JSON。標準入力から読むことがあるので、Concrete を確かめる前に 1 度だけ読む。
fn created_json<R: Read>(command: &Command, stdin: &mut R) -> Result<Option<String>, Failure> {
    match command {
        Command::Create { json, .. } => value_of(json, stdin, "--json").map(Some),
        _ => Ok(None),
    }
}

/// コマンドが 1 つの文書（か 1 つの Concrete）に従うとき、その Concrete を使う前に確かめる。共通の入口で 1 か所に置く。
/// Abstract に違反する Concrete は、その Concrete に従う操作（describe ・ create ・ update ・ validate ・ judge）の
/// どれでも `schema_violation` で断る。従う文書が複数の検証 ・ 描画は、文書ごとに同じ確かめ（`concrete_used`）を行う。
fn guarded_concrete(
    workspace: &Workspace,
    documents: &FsDocuments,
    check: &SchemaCheck,
    command: &Command,
    created: Option<&str>,
) -> Result<Option<Path>, Failure> {
    let directories = schema_directories(command);
    match command {
        Command::Create { .. } => {
            match created.and_then(|json| schema_id_of_bytes(json.as_bytes())) {
                Some(schema_id) => concrete_of(workspace, check, directories, &schema_id),
                None => Ok(None),
            }
        }
        Command::SemanticCreate { schema_id, .. }
        | Command::Describe { schema_id, .. }
        | Command::Improve { schema_id, .. } => {
            concrete_of(workspace, check, directories, schema_id)
        }
        Command::Update { path, .. }
        | Command::SemanticUpdate { path, .. }
        | Command::Judge { path, .. }
        | Command::SemanticValidate { path, .. } => {
            concrete_used(workspace, documents, check, directories, path)
        }
        _ => Ok(None),
    }
}

fn execute<R: Read, W: Write>(
    command: &Command,
    surface: Surface,
    cwd: &FsPath,
    stdin: &mut R,
    output: &mut Output<W>,
) -> Result<(), Stop> {
    let workspace = locate(cwd)?;
    // 文書を読む前に、メモリを予約する。コマンドが終わるまで持つ。取れなければ、文書を読まずに断る。
    let _reservation = match document_paths(command) {
        [] => None,
        paths => Some(Budget::system().reserve(memory_needed(&workspace, paths))?),
    };
    let documents = FsDocuments::new(workspace.root.clone());
    let schemas = schema_directories(command);
    let created = created_json(command, stdin)?;
    // Concrete を確かめる共通の入口。--schemas を渡さないコマンド（search ・ log）は通らない。
    let (check, concrete_path) = match schemas {
        [] => (None, None),
        directories => {
            let check = schemas_of(&workspace, directories)?;
            let concrete =
                guarded_concrete(&workspace, &documents, &check, command, created.as_deref())?;
            (Some(check), concrete)
        }
    };
    let next = |surface: Surface| next_commands(surface, schemas);
    match command {
        Command::Create { path, reason, .. } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let content = created.unwrap_or_default();
            let mut records = open_records(&workspace)?;
            let events = create(
                &FileWriteLock::new(workspace.lock_file.clone()),
                &mut documents.clone(),
                &check,
                &check,
                &texts,
                &mut records,
                &SystemClock,
                CreateInput {
                    path: path.clone(),
                    content: normalized(&content).into_bytes(),
                    reason: Reason::new(reason.clone()),
                    concrete_path,
                    next_commands: next(surface),
                },
            )?;
            finish_events(emit(output, &events))
        }
        Command::SemanticCreate {
            path, schema_id, ..
        } => {
            let check = needed(check)?;
            let event = generation_requested(&check, path, schema_id, &next(surface))?;
            finish_events(emit(output, &[event]))
        }
        Command::Describe {
            path, schema_id, ..
        } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let event = describe(&check, &texts, path, schema_id, &next(surface))?;
            finish_events(emit(output, &[event]))
        }
        Command::Improve { schema_id, .. } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let concrete_path = concrete_path.ok_or_else(|| {
                Failure::new(
                    ErrorCode::SchemaNotFound,
                    schema_id,
                    format!("$id が {schema_id} の Concrete が、--schemas の中に無い"),
                    "--schemas に、その $id の Concrete を持つディレクトリを指定する",
                )
            })?;
            let records = open_records(&workspace)?;
            // 記録にある文書は、コマンドの引数に無い。読む前に、1 つずつ予約を取る。
            let reserved = ReservedDocuments::new(documents.clone(), workspace.root.clone());
            let event = improve(
                &reserved,
                &check,
                &check,
                &texts,
                &records,
                &ImproveInput {
                    schema_id: schema_id.clone(),
                    concrete_path,
                    next_commands: next(surface),
                },
            )?;
            finish_events(emit(output, &[event]))
        }
        Command::Update { path, patch, .. } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let text = value_of(patch, stdin, "--patch")?;
            check_argument(&check, "--patch", &text, ids::PATCH)?;
            let mut records = open_records(&workspace)?;
            let events = update(
                &FileWriteLock::new(workspace.lock_file.clone()),
                &mut documents.clone(),
                &check,
                &check,
                &texts,
                &JsonPatcher,
                &mut records,
                &SystemClock,
                UpdateInput {
                    path: path.clone(),
                    patch: text,
                    concrete_path,
                    next_commands: next(surface),
                },
            )?;
            finish_events(emit(output, &events))
        }
        Command::SemanticUpdate { path, .. } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let violations = current_violations(&documents, &check, path)?;
            let records = open_records(&workspace)?;
            let event = update_requested(
                &documents,
                &check,
                &check,
                &records,
                &texts,
                path,
                &violations,
                &next(surface),
            )?;
            finish_events(emit(output, &[event]))
        }
        Command::Validate { paths, schemas } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let mut records = open_records(&workspace)?;
            let mut violated = false;
            for path in paths {
                let concrete_path = concrete_used(&workspace, &documents, &check, schemas, path)?;
                let events = validate(
                    &documents,
                    &check,
                    &check,
                    &texts,
                    &mut records,
                    &SystemClock,
                    ValidateInput {
                        path: path.clone(),
                        concrete_path,
                        next_commands: next(surface),
                    },
                )?;
                violated |= emit(output, &events)?;
            }
            finish_events(Ok(violated))
        }
        Command::Judge {
            path, judgments, ..
        } => {
            let check = needed(check)?;
            let text = value_of(judgments, stdin, "--judgments")?;
            check_argument(&check, "--judgments", &text, ids::JUDGMENT_RESPONSE)?;
            let response = JudgmentResponse::parse(&text)?;
            let mut records = open_records(&workspace)?;
            let events = semantic_validate(
                &documents,
                &check,
                &check,
                &mut records,
                &SystemClock,
                SemanticValidateInput {
                    path: path.clone(),
                    response,
                    next_commands: next(surface),
                },
            )?;
            finish_events(emit(output, &events))
        }
        Command::SemanticValidate { path, .. } => {
            let check = needed(check)?;
            let texts = MarkdownTexts::new()?;
            let mut records = open_records(&workspace)?;
            let events = validate(
                &documents,
                &check,
                &check,
                &texts,
                &mut records,
                &SystemClock,
                ValidateInput {
                    path: path.clone(),
                    concrete_path,
                    next_commands: next(surface),
                },
            )?;
            // 判定の prompt を依頼するコマンドなので、判定を求める組があれば prompt だけを返す。
            let requested: Vec<Event> = events
                .iter()
                .filter(|event| matches!(event, Event::JudgmentRequested { .. }))
                .cloned()
                .collect();
            if requested.is_empty() {
                finish_events(emit(output, &events))
            } else {
                finish_events(emit(output, &requested))
            }
        }
        Command::Search { paths, conditions } => {
            let conditions: Vec<SearchCondition> = conditions
                .iter()
                .map(|(pointer, value)| SearchCondition {
                    pointer: pointer.clone(),
                    value: value.clone(),
                })
                .collect();
            let event = search_by_conditions(&documents, paths, &conditions)?;
            finish_events(emit(output, &[event]))
        }
        Command::ReceiveMatches { paths, matches } => {
            let check = SchemaCheck::new(Vec::new())?;
            let text = value_of(matches, stdin, "--matches")?;
            check_argument(&check, "--matches", &text, ids::SEARCH_RESPONSE)?;
            let response = SearchResponse::parse(&text)?;
            let event = receive_matches(&documents, paths, &response)?;
            finish_events(emit(output, &[event]))
        }
        Command::SemanticSearch { paths, question } => {
            let check = SchemaCheck::new(Vec::new())?;
            let event = search_requested(
                &documents,
                &check,
                paths,
                question,
                &next_commands(surface, &[]),
            )?;
            finish_events(emit(output, &[event]))
        }
        Command::Log {
            paths,
            limit,
            operation,
        } => {
            let records = open_records(&workspace)?;
            let query = match operation {
                Some(id) => LogQuery::ById(OperationId::new(id)?),
                None => LogQuery::List {
                    paths: paths.clone(),
                    limit: *limit,
                },
            };
            let result = log(&records, query)?;
            emit(output, &result.events)?;
            report_unconfirmed(output, surface, result.unconfirmed)
        }
        Command::History {
            paths,
            locations,
            limit,
            operation,
        } => {
            let operation = operation.as_deref().map(OperationId::new).transpose()?;
            // 記録のファイルが無ければ、何も返さずに終わる。読むだけなので、記録は作らない。
            if !workspace.records_file.exists() {
                return match operation {
                    Some(id) => Err(Stop::Rejected(Failure::new(
                        ErrorCode::OperationNotFound,
                        "",
                        format!("操作 {id} が記録に無い（記録がまだ無い）"),
                        "history で記録に在る操作を確かめる",
                    ))),
                    None => Ok(()),
                };
            }
            let records = open_records(&workspace)?;
            // いまのファイルは、コマンドの引数に無いこともある。読む前に、1 つずつ予約を取る。
            let reserved = ReservedDocuments::new(documents.clone(), workspace.root.clone());
            let result = history(
                &reserved,
                &records,
                &HistoryQuery {
                    paths: paths.clone(),
                    locations: locations.clone(),
                    operation,
                    limit: *limit,
                },
            )?;
            emit(output, &result.events)?;
            report_unconfirmed(output, surface, result.unconfirmed)
        }
        Command::Review {
            paths,
            schemas,
            design_system,
            out,
        } => {
            let check = needed(check)?;
            for path in paths {
                concrete_used(&workspace, &documents, &check, schemas, path)?;
            }
            // 記録のファイルが無ければ、空の記録として読む（記録は作らない）。
            let records = match workspace.records_file.exists() {
                true => open_records(&workspace)?,
                false => RecordStore::in_memory()?,
            };
            let reviewed = review(
                &mut documents.clone(),
                &check,
                &check,
                &HtmlTemplates,
                &records,
                &GitCommits::new(workspace.root.clone()),
                &RenderInput {
                    paths: paths.clone(),
                    design_system: design_system.clone(),
                    out: out.clone(),
                },
            )
            .map_err(Stop::RejectedAll)?;
            let events: Vec<Event> = reviewed.into_iter().map(Event::Reviewed).collect();
            finish_events(emit(output, &events))
        }
        Command::Render {
            paths,
            schemas,
            design_system,
            out,
        } => {
            let check = needed(check)?;
            for path in paths {
                concrete_used(&workspace, &documents, &check, schemas, path)?;
            }
            let rendered = render(
                &mut documents.clone(),
                &check,
                &check,
                &HtmlTemplates,
                &RenderInput {
                    paths: paths.clone(),
                    design_system: design_system.clone(),
                    out: out.clone(),
                },
            )
            .map_err(Stop::RejectedAll)?;
            let events: Vec<Event> = rendered.into_iter().map(Event::Rendered).collect();
            finish_events(emit(output, &events))
        }
    }
}

/// 開く文書の大きさに合わせて、読む前にメモリの予約を取る Documents。
/// 開く文書が引数でなく記録で決まるコマンド（improve）が使う。文書は 1 つずつ処理するので、予約も 1 つだけ持ち、
/// 次の文書を読む前に手放す。書く操作は使わない。
struct ReservedDocuments {
    inner: FsDocuments,
    root: PathBuf,
    held: Mutex<Option<budget::Reservation>>,
}

impl ReservedDocuments {
    fn new(inner: FsDocuments, root: PathBuf) -> Self {
        Self {
            inner,
            root,
            held: Mutex::new(None),
        }
    }
}

impl Documents for ReservedDocuments {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // 前の文書の予約を手放してから、次の予約を取る。
        *held = None;
        let size = fs::metadata(join_under(&self.root, path)).map_or(0, |metadata| metadata.len());
        *held = Some(Budget::system().reserve(budget::estimate(size))?);
        self.inner.read(path)
    }

    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure> {
        self.inner.write_temporary(path, content)
    }

    fn sync_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        self.inner.sync_temporary(path)
    }

    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        self.inner.rename_temporary(path)
    }

    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        self.inner.remove_temporary(path)
    }
}

/// コマンドが開く文書の path。開かないコマンド（create ・ semantic create ・ log など）は空。
fn document_paths(command: &Command) -> &[Path] {
    match command {
        Command::Update { path, .. }
        | Command::SemanticUpdate { path, .. }
        | Command::Judge { path, .. }
        | Command::SemanticValidate { path, .. } => std::slice::from_ref(path),
        Command::Validate { paths, .. }
        | Command::Render { paths, .. }
        | Command::Review { paths, .. }
        | Command::History { paths, .. }
        | Command::Search { paths, .. }
        | Command::ReceiveMatches { paths, .. }
        | Command::SemanticSearch { paths, .. } => paths,
        _ => &[],
    }
}

/// 文書を1つずつ処理するので、必要なメモリは、いちばん大きい文書の見積もりにする。
/// 大きさを調べられない文書（無い ・ 権限が無い）は 0 バイトとして見積もる。その失敗は、読むときに返る。
fn memory_needed(workspace: &Workspace, paths: &[Path]) -> u64 {
    let largest = paths
        .iter()
        .filter_map(|path| fs::metadata(join_under(&workspace.root, path)).ok())
        .map(|metadata| metadata.len())
        .max()
        .unwrap_or(0);
    budget::estimate(largest)
}

/// 確定のない意図を、rejected として書く。あれば、コマンドは失敗で終わる。
fn report_unconfirmed<W: Write>(
    output: &mut Output<W>,
    surface: Surface,
    unconfirmed: Vec<Failure>,
) -> Result<(), Stop> {
    if unconfirmed.is_empty() {
        return Ok(());
    }
    for failure in unconfirmed {
        let rejection = rejection_for(failure, Call::new("log").render(surface));
        output.line(&Event::Rejected(rejection).to_json())?;
    }
    Err(Stop::Reported)
}
