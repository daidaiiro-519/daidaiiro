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

#[test]
fn ツールの一覧は_6_つで_名前は_コマンド名と同じ() {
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
        ["create", "update", "validate", "search", "log", "render"]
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
    assert_eq!(shapes, vec![(true, true, true); 6]);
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
    let blocks = texts(&create_plan(&mut session));
    let body = &blocks[2];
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
    let blocks = texts(&create_plan(&mut session));
    let body = &blocks[2];
    assert!(
        body.contains(r#"呼ぶツール: validate ／ 引数: {"paths":["schedule.json"],"schemas":["schemas"],"judgments": <response の形に従う JSON>}"#)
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
        "validate",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"], "judgments": judgments(&hash)}),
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
fn 判定の記録の次にすることも_ツールの呼び出しの形になる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let hash = parsed(&texts(&create_plan(&mut session))[0])["contentHash"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = session.call(
        "validate",
        json!({"paths": ["schedule.json"], "schemas": ["schemas"], "judgments": judgments(&hash)}),
    );
    let next = parsed(&texts(&result)[0])["next"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        next,
        r#"呼ぶツール: update ／ 引数: {"path":"schedule.json","schemas":["schemas"]}"#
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
fn 直す依頼の返し方も_ツールの呼び出しの形になる() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    create_plan(&mut session);
    let result = session.call(
        "update",
        json!({"path": "schedule.json", "schemas": ["schemas"]}),
    );
    let blocks = texts(&result);
    assert!(
        blocks[1].contains(r#"呼ぶツール: update ／ 引数: {"path":"schedule.json","schemas":["schemas"],"patch": <response の形に従う JSON Patch>}"#),
        "{}",
        blocks[1]
    );
}

#[test]
fn 作成の依頼は_json_が無く_schemaid_があるときに返る() {
    let repository = Repository::new();
    let mut session = Session::start(&repository);
    let result = session.call(
        "create",
        json!({"path": "new.json", "schemas": ["schemas"], "schemaId": "urn:example:schedule:v1"}),
    );
    let event = parsed(&texts(&result)[0]);
    assert_eq!(
        (event["event"].clone(), event["prompt"]["next"].clone()),
        (
            json!("generation_requested"),
            json!(
                r#"呼ぶツール: create ／ 引数: {"path":"new.json","schemas":["schemas"],"json": <response の形に従う JSON ドキュメント>,"reason": <作成の理由>}"#
            )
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
                r#"呼ぶツール: create ／ 引数: {"path":"nothing.json","schemas":["schemas"],"schemaId": <Concrete の $id>}"#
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
