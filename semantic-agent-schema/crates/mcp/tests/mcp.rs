//! MCP サーバーの試験。実行ファイルを起動して、標準入出力に JSON-RPC（1 行 1 メッセージ）を流す。
//! 試験ごとに別の一時の git リポジトリを使う。git が無い環境では、試験は失敗する（git を前提にする）。

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const SCHEDULE_SCHEMA: &str =
    include_str!("../../adapters/tests/scenarios/fixtures/schedule.schema.json");

/// 試験ごとの一時の git リポジトリ。落とすときに消す。
struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("mcp-{}-{number}", std::process::id()));
        fs::create_dir_all(dir.join("schemas")).unwrap();
        let status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .expect("git を起動できない");
        assert!(status.success());
        fs::write(dir.join("schemas/schedule.schema.json"), SCHEDULE_SCHEMA).unwrap();
        Self(dir)
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 起動した MCP サーバーとの 1 回の会話。
struct Session {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Session {
    /// 起動して、initialize まで済ませる。
    fn start(repository: &Repository) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_semantic-agent-schema-mcp"))
            .current_dir(&repository.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("MCP サーバーを起動できない");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut session = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }),
        );
        session.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        session
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// リクエストを送り、同じ id の応答の `result` を返す。
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id, "応答 {line}");
        response["result"].clone()
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": arguments}))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 同じ引数を、コマンド行の入口（CLI と同じユースケースの呼び出し）で実行して出たイベントの並び。
fn cli_events(repository: &Repository, argv: &[&str]) -> Vec<Value> {
    let argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
    let mut buffer: Vec<u8> = Vec::new();
    semantic_agent_schema_adapters::compose::run(
        &argv,
        &repository.0,
        &mut std::io::empty(),
        &mut semantic_agent_schema_adapters::output::Output::new(&mut buffer),
    );
    String::from_utf8(buffer)
        .unwrap()
        .lines()
        .map(parsed)
        .collect()
}

/// 本文の、返し方の節より前。返し方は、入口ごとに次にすることの書き方が違う。
fn before_how(body: &str) -> &str {
    body.split("\n## 返し方\n").next().unwrap_or(body)
}

/// 結果の content の text の並び。
fn texts(result: &Value) -> Vec<String> {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect()
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

const PLAN: &str = r#"{"$schema":"urn:example:schedule:v1","title":"設計を見直す","tasks":[{"name":"資料を作る"}]}"#;

fn create_plan(session: &mut Session) -> Value {
    session.call(
        "create",
        json!({"path": "schedule.json", "schemas": ["schemas"], "json": parsed(PLAN), "reason": "予定を作る"}),
    )
}

/// 判定の依頼の本文から、判定する組（rule と位置）を読む。
fn pairs_of(body: &str) -> Vec<(String, String)> {
    let mut rule = String::new();
    let mut in_targets = false;
    let mut pairs = Vec::new();
    for line in body.lines() {
        if let Some(id) = line
            .strip_prefix("## `")
            .and_then(|rest| rest.strip_suffix('`'))
        {
            rule = id.to_owned();
            in_targets = false;
        } else if line.starts_with("- 対象の位置") {
            in_targets = true;
        } else if in_targets && line.starts_with("- ") {
            in_targets = false;
        } else if let Some(location) = line
            .strip_prefix("  - `")
            .and_then(|rest| rest.strip_suffix('`'))
            .filter(|_| in_targets)
        {
            pairs.push((rule.clone(), location.to_owned()));
        }
    }
    pairs
}

/// 作成のあと、先に返った Concrete の判定の依頼にすべて verified で答え、インスタンスの判定の依頼（JSON と本文）を返す。
fn instance_request(session: &mut Session) -> Vec<String> {
    let created = texts(&create_plan(session));
    let concrete_body = &created[2];
    let hash = concrete_body
        .split("contentHash `")
        .nth(1)
        .and_then(|rest| rest.split('`').next())
        .unwrap()
        .to_owned();
    let answers: Vec<Value> = pairs_of(concrete_body)
        .into_iter()
        .map(|(rule, location)| json!({"rule": rule, "instanceLocation": location, "verdict": "verified", "reason": "試験の理由"}))
        .collect();
    session.call(
        "judge",
        json!({"path": "schemas/schedule.schema.json", "schemas": ["schemas"], "judgments": {"contentHash": hash, "judgments": answers}}),
    );
    let result = session.call(
        "validate",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"]}),
    );
    // 先頭の validated を除き、判定の依頼の JSON と本文を返す。
    texts(&result).split_off(1)
}

#[test]
fn ツールの一覧は_9_つで_名前は_コマンド名と同じ() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let listed = session.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "describe", "create", "update", "validate", "judge", "render", "history", "improve",
            "review"
        ]
    );
}

#[test]
fn ツールの名前と数は_コマンド行の一覧と同じ() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let listed = session.request("tools/list", json!({}));
    let tools: Vec<String> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    let commands: Vec<String> = cli_events(&repository, &["--help"])[0]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command["command"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!((tools.len(), tools), (9, commands));
}

#[test]
fn 更新のツールに_patch_が無ければ_iserror_で_rejected() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call(
        "update",
        json!({"path": "schedule.json", "schemas": ["schemas"]}),
    );
    assert_eq!(
        (
            parsed(&texts(&result)[0])["code"].clone(),
            result["isError"].clone()
        ),
        (json!("arguments_invalid"), json!(true))
    );
}

#[test]
fn 各ツールの_inputschema_は_properties_を持つ_object_で_schema_を持たない() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let listed = session.request("tools/list", json!({}));
    let schemas: Vec<&Value> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| &tool["inputSchema"])
        .collect();
    let shapes: Vec<(bool, bool, bool)> = schemas
        .iter()
        .map(|schema| {
            (
                schema["type"] == "object",
                schema["properties"]
                    .as_object()
                    .is_some_and(|p| !p.is_empty()),
                schema.get("$schema").is_none(),
            )
        })
        .collect();
    assert_eq!(shapes, vec![(true, true, true); 9]);
}

#[test]
fn 引数ごとに_description_を持つ() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let listed = session.request("tools/list", json!({}));
    let undescribed: Vec<String> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|tool| {
            let name = tool["name"].as_str().unwrap().to_owned();
            tool["inputSchema"]["properties"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, property)| property["description"].as_str().is_none_or(str::is_empty))
                .map(move |(key, _)| format!("{name}.{key}"))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(undescribed, Vec::<String>::new());
}

#[test]
fn ツールは_structuredcontent_と_outputschema_を持たない() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let listed = session.request("tools/list", json!({}));
    let result = create_plan(&mut session);
    let outputs = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|tool| tool.get("outputSchema").is_some())
        .count();
    assert_eq!(
        (outputs, result.get("structuredContent").is_some()),
        (0, false)
    );
}

#[test]
fn 作成の結果は_created_と_judgment_requested_の_json_と_本文の_text_になる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = create_plan(&mut session);
    let blocks = texts(&result);
    let events: Vec<&str> = blocks[..2]
        .iter()
        .map(|block| parsed_event(block))
        .collect();
    assert_eq!(
        (events, blocks.len(), result["isError"].clone()),
        (vec!["created", "judgment_requested"], 3, json!(false))
    );
}

fn parsed_event(block: &str) -> &'static str {
    match parsed(block)["event"].as_str().unwrap() {
        "created" => "created",
        "judgment_requested" => "judgment_requested",
        other => panic!("想定外のイベント {other}"),
    }
}

#[test]
fn 判定の依頼の_json_は_text_を持たない() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let blocks = texts(&create_plan(&mut session));
    assert!(parsed(&blocks[1]).get("text").is_none());
}

#[test]
fn 本文の_text_は_実際の改行を持ち_見出しが行頭にある() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let blocks = instance_request(&mut session);
    let body = &blocks[1];
    assert!(
        body.contains('\n')
            && !body.contains("\\n")
            && body.lines().any(|line| line == "## `task-verb`"),
        "{body}"
    );
}

#[test]
fn 本文の返し方は_ツールの呼び出しの形で_コマンド行を含まない() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let blocks = instance_request(&mut session);
    let body = &blocks[1];
    assert!(
        body.contains(r#"呼ぶツール: judge ／ 引数: {"path":"schedule.json","schemas":["schemas"],"judgments": <response の形に従う JSON>}"#)
            && !body.contains("semantic-agent-schema "),
        "{body}"
    );
}

/// 判定の依頼に従って作る judgments（task-verb だけ violated）。
fn judgments(hash: &str) -> Value {
    let judgment = |rule: &str, location: &str, verdict: &str| json!({"rule": rule, "instanceLocation": location, "verdict": verdict, "reason": "試験の理由"});
    json!({
        "contentHash": hash,
        "judgments": [
            judgment("title-subject", "/title", "verified"),
            judgment("title-no-date", "/title", "verified"),
            judgment("task-verb", "/tasks/0/name", "violated"),
        ]
    })
}

#[test]
fn 判定を記録した結果は_violated_を含んでも_iserror_が偽() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let hash = parsed(&texts(&create_plan(&mut session))[0])["contentHash"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = session.call(
        "judge",
        json!({"path": "schedule.json", "schemas": ["schemas"], "judgments": judgments(&hash)}),
    );
    let first = parsed(&texts(&result)[0]);
    assert_eq!(
        (
            first["event"].clone(),
            first["counts"]["violated"].clone(),
            result["isError"].clone()
        ),
        (json!("judged"), json!(1), json!(false))
    );
}

#[test]
fn 機械的な検証の結果は_validated_で_iserror_が偽() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    create_plan(&mut session);
    let result = session.call(
        "validate",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"]}),
    );
    assert_eq!(
        (
            parsed(&texts(&result)[0])["event"].clone(),
            result["isError"].clone()
        ),
        (json!("validated"), json!(false))
    );
}

#[test]
fn violated_の判定のあとの直す依頼は_ツールの呼び出しの形で_update_を指す() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let hash = parsed(&texts(&create_plan(&mut session))[0])["contentHash"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = session.call(
        "judge",
        json!({"path": "schedule.json", "schemas": ["schemas"], "judgments": judgments(&hash)}),
    );
    let blocks = texts(&result);
    let events: Vec<String> = blocks[..2]
        .iter()
        .map(|block| parsed(block)["event"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        (
            events,
            parsed(&blocks[0]).get("next").is_none(),
            blocks[2].contains(r#"呼ぶツール: update ／ 引数: {"path":"schedule.json","schemas":["schemas"],"patch": <response の形に従う JSON Patch>}"#)
                && !blocks[2].contains("semantic-agent-schema ")
        ),
        (
            vec!["judged".to_owned(), "update_requested".to_owned()],
            true,
            true
        )
    );
}

#[test]
fn path_が無い引数の違反は_iserror_で_rejected_の_json_を返す() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call("create", json!({"schemas": ["schemas"], "json": {"a": 1}}));
    let event = parsed(&texts(&result)[0]);
    assert_eq!(
        (
            event["event"].clone(),
            event["code"].clone(),
            result["isError"].clone()
        ),
        (json!("rejected"), json!("arguments_invalid"), json!(true))
    );
}

#[test]
fn 知らない引数は_iserror_で_引数の名前を含む_rejected_になる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call(
        "validate",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"], "unknown": 1}),
    );
    let event = parsed(&texts(&result)[0]);
    assert_eq!(
        (
            event["event"].clone(),
            event["message"]
                .as_str()
                .unwrap()
                .contains("'unknown' was unexpected"),
            result["isError"].clone()
        ),
        (json!("rejected"), true, json!(true))
    );
}

#[test]
fn 照合の拒否も_iserror_で_次にすることはツールの呼び出しの形() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call(
        "validate",
        json!({"paths": ["nothing.json"], "schemas": ["schemas"]}),
    );
    let event = parsed(&texts(&result)[0]);
    assert_eq!(
        (
            event["code"].clone(),
            event["next"].clone(),
            result["isError"].clone()
        ),
        (
            json!("file_not_found"),
            json!(
                r#"呼ぶツール: describe ／ 引数: {"path":"nothing.json","schemas":["schemas"],"schemaId": <Concrete の $id>}"#
            ),
            json!(true)
        )
    );
}

#[test]
fn 知らないツールは_プロトコルの誤りで返す() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.request("tools/call", json!({"name": "nothing", "arguments": {}}));
    assert!(result.is_null());
}

#[test]
fn version_を指定すると_名前と版の_json_を1行で出して_終了コード_0() {
    let output = Command::new(env!("CARGO_BIN_EXE_semantic-agent-schema-mcp"))
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("MCP サーバーを起動できない");
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert_eq!(
        parsed(&text),
        json!({
            "event": "version",
            "name": "semantic-agent-schema-mcp",
            "version": env!("CARGO_PKG_VERSION")
        })
    );
}

// ---- 生成の依頼（describe）と判定を受け取る（judge） ----

fn describe_tool(session: &mut Session) -> Value {
    session.call(
        "describe",
        json!({"path": "new.json", "schemas": ["schemas"], "schemaId": "urn:example:schedule:v1"}),
    )
}

#[test]
fn 生成の依頼のツールは_described_の_json_と本文の_text_を返す() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = describe_tool(&mut session);
    let blocks = texts(&result);
    assert_eq!(
        (
            parsed(&blocks[0])["event"].clone(),
            parsed(&blocks[0]).get("text").is_none(),
            blocks.len(),
            result["isError"].clone()
        ),
        (json!("described"), true, 2, json!(false))
    );
}

#[test]
fn 生成の依頼の本文は_コマンド行の入口と返し方の前まで同じ() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let body = texts(&describe_tool(&mut session))[1].clone();
    let cli = cli_events(
        &repository,
        &[
            "describe",
            "new.json",
            "--schemas",
            "schemas",
            "--schema",
            "urn:example:schedule:v1",
        ],
    );
    assert_eq!(
        before_how(&body),
        before_how(cli[0]["text"].as_str().unwrap())
    );
}

#[test]
fn 生成の依頼の返し方は_作成のツールの呼び出しの形() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let body = texts(&describe_tool(&mut session))[1].clone();
    assert!(
        body.contains(r#"呼ぶツール: create ／ 引数: {"path":"new.json","schemas":["schemas"],"json": <response の形に従う JSON ドキュメント>,"reason": <作成の理由>}"#)
            && !body.contains("semantic-agent-schema "),
        "{body}"
    );
}

#[test]
fn 生成の依頼のツールの引数が足りなければ_iserror_で_rejected() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call(
        "describe",
        json!({"path": "new.json", "schemas": ["schemas"]}),
    );
    assert_eq!(
        (
            parsed(&texts(&result)[0])["code"].clone(),
            result["isError"].clone()
        ),
        (json!("arguments_invalid"), json!(true))
    );
}

#[test]
fn 判定のツールは_judged_を返し_コマンド行の入口と同じ件数になる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let hash = parsed(&texts(&create_plan(&mut session))[0])["contentHash"]
        .as_str()
        .unwrap()
        .to_owned();
    let response = judgments(&hash);
    let result = session.call(
        "judge",
        json!({"path": "schedule.json", "schemas": ["schemas"], "judgments": response}),
    );
    let first = parsed(&texts(&result)[0]);
    let cli = cli_events(
        &repository,
        &[
            "judge",
            "schedule.json",
            "--schemas",
            "schemas",
            "--judgments",
            &response.to_string(),
        ],
    );
    assert_eq!(
        (first["event"].clone(), first["counts"].clone()),
        (json!("judged"), cli[0]["counts"].clone())
    );
}

#[test]
fn 判定のツールに_特定できない組があれば_iserror_で_rejected() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let hash = parsed(&texts(&create_plan(&mut session))[0])["contentHash"]
        .as_str()
        .unwrap()
        .to_owned();
    let unknown = json!({"contentHash": hash, "judgments": [{"rule": "title-subject", "instanceLocation": "/none", "verdict": "verified", "reason": "理由"}]});
    let result = session.call(
        "judge",
        json!({"path": "schedule.json", "schemas": ["schemas"], "judgments": unknown}),
    );
    assert_eq!(
        (
            parsed(&texts(&result)[0])["code"].clone(),
            result["isError"].clone()
        ),
        (json!("response_mismatch"), json!(true))
    );
}

// ---- x-prompt の改善（improve） ----

fn improve_tool(session: &mut Session) -> Value {
    session.call(
        "improve",
        json!({"schemas": ["schemas"], "schemaId": "urn:example:schedule:v1"}),
    )
}

const IMPROVE_ARGV: [&str; 5] = [
    "improve",
    "--schemas",
    "schemas",
    "--schema",
    "urn:example:schedule:v1",
];

/// Concrete を判定済みにし、インスタンスの最初の組を unverified、残りを verified で判定して記録する。
fn record_unverified(session: &mut Session) {
    let body = instance_request(session)[1].clone();
    let hash = body
        .split("contentHash `")
        .nth(1)
        .and_then(|rest| rest.split('`').next())
        .unwrap()
        .to_owned();
    let answers: Vec<Value> = pairs_of(&body)
        .into_iter()
        .enumerate()
        .map(|(index, (rule, location))| {
            let verdict = if index == 0 { "unverified" } else { "verified" };
            json!({"rule": rule, "instanceLocation": location, "verdict": verdict, "reason": "試験の理由"})
        })
        .collect();
    session.call(
        "judge",
        json!({"path": "schedule.json", "schemas": ["schemas"], "judgments": {"contentHash": hash, "judgments": answers}}),
    );
}

#[test]
fn 改善のツールは_concrete_に判定の無い組があれば_判定の依頼を先に返し_コマンド行の入口と同じになる()
 {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let blocks = texts(&improve_tool(&mut session));
    let cli = cli_events(&repository, &IMPROVE_ARGV);
    assert_eq!(
        (
            parsed(&blocks[0])["event"].clone(),
            parsed(&blocks[0])["counts"].clone(),
            before_how(&blocks[1]).to_owned()
        ),
        (
            json!("judgment_requested"),
            cli[0]["counts"].clone(),
            before_how(cli[0]["text"].as_str().unwrap()).to_owned()
        )
    );
}

#[test]
fn 改善のツールは_unverified_を位置ごとにまとめた依頼を返し_本文は返し方の前まで_コマンド行の入口と同じ()
 {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    record_unverified(&mut session);
    let result = improve_tool(&mut session);
    let blocks = texts(&result);
    let cli = cli_events(&repository, &IMPROVE_ARGV);
    assert_eq!(
        (
            parsed(&blocks[0])["event"].clone(),
            before_how(&blocks[1]).to_owned(),
            result["isError"].clone()
        ),
        (
            json!("improvement_requested"),
            before_how(cli[0]["text"].as_str().unwrap()).to_owned(),
            json!(false)
        )
    );
}

#[test]
fn 改善の依頼の返し方は_concrete_の更新のツールの呼び出しの形() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    record_unverified(&mut session);
    let body = texts(&improve_tool(&mut session))[1].clone();
    assert!(
        body.contains(r#"呼ぶツール: update ／ 引数: {"path":"schemas/schedule.schema.json","schemas":["schemas"],"patch": <response の形に従う JSON Patch>}"#)
            && !body.contains("semantic-agent-schema "),
        "{body}"
    );
}

#[test]
fn 改善のツールの引数が足りなければ_iserror_で_rejected() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call("improve", json!({"schemas": ["schemas"]}));
    assert_eq!(
        (
            parsed(&texts(&result)[0])["code"].clone(),
            result["isError"].clone()
        ),
        (json!("arguments_invalid"), json!(true))
    );
}

/// 記録に残っている操作の列（作成 → 更新）を作る。
fn create_then_update(session: &mut Session) {
    create_plan(session);
    session.call(
        "update",
        json!({"path": "schedule.json", "schemas": ["schemas"], "patch": [{"op": "replace", "path": "/title", "value": "設計を直す", "reason": "題名を直す"}]}),
    );
}

#[test]
fn 記録の参照のツールは_コマンド行の入口と同じ_operation_listed_を返す() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    create_then_update(&mut session);
    let result = session.call("history", json!({}));
    let mcp: Vec<Value> = texts(&result).iter().map(|text| parsed(text)).collect();
    let cli = cli_events(&repository, &["history"]);
    assert_eq!(
        (mcp.clone(), mcp[0]["event"].clone(), mcp.len()),
        (cli, json!("operation_listed"), 2)
    );
}

#[test]
fn 記録の参照のツールは_位置と操作の_id_で絞れる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    create_then_update(&mut session);
    let by_location = session.call("history", json!({"location": ["/title"], "limit": 1}));
    let by_id = session.call("history", json!({"operation": "update:2"}));
    let shown =
        |result: &Value| -> Vec<Value> { texts(result).iter().map(|text| parsed(text)).collect() };
    assert_eq!(
        (shown(&by_location), shown(&by_id),),
        (
            cli_events(
                &repository,
                &["history", "--location", "/title", "--limit", "1"]
            ),
            cli_events(&repository, &["history", "--operation", "update:2"]),
        )
    );
}

#[test]
fn 存在しない操作を指すと_iserror_で_operation_not_found() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    create_then_update(&mut session);
    let result = session.call("history", json!({"operation": "update:9"}));
    assert_eq!(
        (
            parsed(&texts(&result)[0])["code"].clone(),
            result["isError"].clone()
        ),
        (json!("operation_not_found"), json!(true))
    );
}

fn write_design(repository: &Repository) {
    let write = |path: &str, content: &str| {
        let file = repository.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    };
    write(
        "design/system.json",
        include_str!("../../adapters/tests/scenarios/fixtures/review-design.system.json")
            .replace("\"memo\"", "\"schedule\"")
            .replace("templates/memo.html", "templates/schedule.html")
            .as_str(),
    );
    write(
        "design/system.tokens.json",
        include_str!("../../adapters/tests/scenarios/fixtures/review-design.tokens.json"),
    );
    write(
        "design/templates/schedule.html",
        "{% for c in changes %}<i data-at=\"{{ c.location }}\"></i>{% endfor %}<h1>{{ value.title }}</h1>",
    );
}

#[test]
fn 変更の確認のツールは_コマンド行の入口と同じ_reviewed_と同じ_html_になる() {
    let repository = Repository::new();
    write_design(&repository);
    let mut session = Session::start(&repository);
    create_plan(&mut session);
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@e",
            "commit",
            "-q",
            "-m",
            "作成",
        ][..],
    ] {
        let status = Command::new("git")
            .args(args)
            .current_dir(&repository.0)
            .status()
            .unwrap();
        assert!(status.success());
    }
    session.call(
        "update",
        json!({"path": "schedule.json", "schemas": ["schemas"], "patch": [{"op": "replace", "path": "/title", "value": "設計を直す", "reason": "題名を直す"}]}),
    );
    let result = session.call(
        "review",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"], "designSystem": "design/system.json", "out": "site"}),
    );
    let mcp: Vec<Value> = texts(&result).iter().map(|text| parsed(text)).collect();
    let mcp_html = fs::read_to_string(repository.0.join("site/schedule.html")).unwrap();
    let cli = cli_events(
        &repository,
        &[
            "review",
            "schedule.json",
            "--schemas",
            "schemas",
            "--design-system",
            "design/system.json",
            "--out",
            "site",
        ],
    );
    let cli_html = fs::read_to_string(repository.0.join("site/schedule.html")).unwrap();
    assert_eq!(
        (mcp.clone(), mcp_html, mcp[0]["event"].clone()),
        (cli, cli_html, json!("reviewed"))
    );
}

/// 入口ごとに形が違う項目（次にすること ・ 依頼の指示 ・ 本文）を除いたイベントの並び。
fn without_entrance_fields(events: &[Value]) -> Vec<Value> {
    events
        .iter()
        .map(|event| {
            let mut event = event.clone();
            if let Some(object) = event.as_object_mut() {
                for key in ["next", "instruction", "text"] {
                    object.remove(key);
                }
            }
            event
        })
        .collect()
}

/// 結果の content の text の並びを、本文の text を持たない JSON のイベントの並びにする。
fn mcp_events(result: &Value) -> Vec<Value> {
    let events: Vec<Value> = texts(result)
        .iter()
        .filter_map(|text| serde_json::from_str(text).ok())
        .filter(|event: &Value| event.is_object())
        .collect();
    without_entrance_fields(&events)
}

#[test]
fn 描画のツールは_コマンド行の入口と同じイベントの並びと_html_になる() {
    let repository = Repository::new();
    write_design(&repository);
    let mut session = Session::start(&repository);
    create_plan(&mut session);
    let result = session.call(
        "render",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"], "designSystem": "design/system.json", "out": "site"}),
    );
    let mcp_html = fs::read(repository.0.join("site/schedule.html")).unwrap();
    fs::remove_dir_all(repository.0.join("site")).unwrap();
    let cli = cli_events(
        &repository,
        &[
            "render",
            "schedule.json",
            "--schemas",
            "schemas",
            "--design-system",
            "design/system.json",
            "--out",
            "site",
        ],
    );
    let cli_html = fs::read(repository.0.join("site/schedule.html")).unwrap();
    assert_eq!(
        (mcp_events(&result), mcp_html),
        (without_entrance_fields(&cli), cli_html)
    );
}
