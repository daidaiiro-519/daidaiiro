//! ユースケース search（検索）。二段で行う。
//! 問いで探すときは、依頼（`search_requested`：範囲の path とハッシュだけを渡す）→
//! AI が探した matches の受け取り（`receive_matches`：出どころを確かめる）。
//! 条件で探すときは、一段（`search_by_conditions`：範囲の文書を読んで、すべての条件を満たすものを返す）。
//! どれも文書も記録も変えない。

use semantic_agent_schema_domain::{ContentHash, Document, ErrorCode, Failure, Path, Pointer, ids};
use serde_json::{Value, json};

use crate::events::event::Event;
use crate::events::next_commands::NextCommands;
use crate::events::prompt::not_found;
use crate::ports::{Documents, Schemas};
use crate::use_cases::subschema::Resource;

/// 検索の prompt。範囲の文書の path とハッシュだけを渡し、内容は貼らない。
#[derive(Debug, Clone, PartialEq)]
pub struct SearchPrompt {
    pub question: String,
    pub documents: Vec<(Path, ContentHash)>,
    /// AI が作って渡すものが従う JSON Schema の中身（search-response）。
    pub response_schema: Value,
    pub next: String,
}

impl SearchPrompt {
    pub(crate) fn to_json(&self) -> Value {
        let documents: Vec<Value> = self
            .documents
            .iter()
            .map(|(path, hash)| json!({"path": path.as_str(), "hash": hash.as_str()}))
            .collect();
        json!({
            "question": self.question,
            "documents": documents,
            "response": self.response_schema,
            "next": self.next,
        })
    }
}

/// 見つけた位置の 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedLocation {
    pub path: Path,
    /// 見つけた時点の文書のハッシュ。
    pub hash: ContentHash,
    pub instance_location: Pointer,
    /// 問いで探したときの理由。条件で探したときは無い。
    pub reason: Option<String>,
}

/// 検索の結果。範囲の中だけを探した位置の一覧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub range: Vec<Path>,
    pub matches: Vec<MatchedLocation>,
}

impl SearchResult {
    pub(crate) fn to_json(&self) -> Value {
        let range: Vec<&str> = self.range.iter().map(Path::as_str).collect();
        let matches: Vec<Value> = self
            .matches
            .iter()
            .map(|found| {
                let mut object = json!({
                    "path": found.path.as_str(),
                    "hash": found.hash.as_str(),
                    "instanceLocation": found.instance_location.as_str(),
                });
                if let (Some(reason), Some(map)) = (&found.reason, object.as_object_mut()) {
                    map.insert("reason".to_owned(), json!(reason));
                }
                object
            })
            .collect();
        json!({"event": "found", "range": range, "matches": matches})
    }
}

/// 条件 1 件。その位置の値が、`value` と同じであること。
#[derive(Debug, Clone, PartialEq)]
pub struct SearchCondition {
    pub pointer: Pointer,
    pub value: Value,
}

/// AI が返した matches の 1 件（search-response.schema.json の形）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseMatch {
    pub path: Path,
    pub hash: ContentHash,
    pub instance_location: Pointer,
    pub reason: String,
}

/// 検索の response。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResponse {
    pub matches: Vec<ResponseMatch>,
}

impl SearchResponse {
    /// response の JSON の文字列から読む。スキーマへの適合は、呼び出し側が先に検査する。
    /// JSON として読めなければ `invalid_json`、形が違えば `response_mismatch`。
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let value: Value = serde_json::from_str(text).map_err(|error| {
            Failure::new(
                ErrorCode::InvalidJson,
                "",
                format!("検索の response が JSON として読めない（{error}）"),
                "JSON の文法を直して、同じコマンドをもう一度実行する",
            )
        })?;
        let items = value
            .get("matches")
            .and_then(Value::as_array)
            .ok_or_else(|| shape("matches が無い"))?;
        let matches = items
            .iter()
            .map(match_of)
            .collect::<Result<Vec<ResponseMatch>, Failure>>()?;
        Ok(Self { matches })
    }
}

fn shape(what: &str) -> Failure {
    Failure::new(
        ErrorCode::ResponseMismatch,
        "",
        format!("検索の response の形が違う（{what}）"),
        "search-response のスキーマに従う response を作って、同じコマンドをもう一度実行する",
    )
}

fn match_of(item: &Value) -> Result<ResponseMatch, Failure> {
    let text = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| shape(&format!("matches の要素に {key} が無い")))
    };
    Ok(ResponseMatch {
        path: Path::new(text("path")?)?,
        hash: ContentHash::parse(text("hash")?)?,
        instance_location: Pointer::new(text("instanceLocation")?)?,
        reason: text("reason")?.to_owned(),
    })
}

fn arguments_invalid(message: &str, next_action: &str) -> Failure {
    Failure::new(
        ErrorCode::ArgumentsInvalid,
        "",
        message.to_owned(),
        next_action,
    )
}

fn require_range(paths: &[Path]) -> Result<(), Failure> {
    if paths.is_empty() {
        return Err(arguments_invalid(
            "検索の範囲の path が 1 つも無い",
            "範囲の JSON ドキュメントの path を 1 つ以上指定する",
        ));
    }
    Ok(())
}

fn read_document<D: Documents>(documents: &D, path: &Path) -> Result<Document, Failure> {
    let content = documents.read(path)?.ok_or_else(|| not_found(path))?;
    Ok(Document::new(path.clone(), content))
}

fn parse_json(document: &Document) -> Result<Value, Failure> {
    serde_json::from_slice(document.content()).map_err(|error| {
        Failure::new(
            ErrorCode::InvalidJson,
            document.path().as_str(),
            format!("{} が JSON として読めない（{error}）", document.path()),
            "JSON の文法を直す",
        )
    })
}

/// 問いで探す prompt を返す。範囲の文書の path とハッシュだけを渡す。
///
/// 事前：範囲の文書が作成済みである。事後：文書も記録も変わらない。
pub fn search_requested<D: Documents, S: Schemas>(
    documents: &D,
    schemas: &S,
    paths: &[Path],
    question: &str,
    next_commands: &NextCommands,
) -> Result<Event, Failure> {
    require_range(paths)?;
    if question.is_empty() {
        return Err(arguments_invalid(
            "検索の問いが空である",
            "探したいことを問いに書いて、同じコマンドをもう一度実行する",
        ));
    }
    let listed = paths
        .iter()
        .map(|path| read_document(documents, path).map(|d| (path.clone(), d.hash().clone())))
        .collect::<Result<Vec<_>, Failure>>()?;
    let response_schema = Resource::parse(&schemas.definition(ids::SEARCH_RESPONSE)?)?.value;
    Ok(Event::SearchRequested(SearchPrompt {
        question: question.to_owned(),
        documents: listed,
        response_schema,
        next: next_commands.search_matches(paths),
    }))
}

/// 条件で探す。範囲の文書のうち、すべての条件の位置の値が条件の値と同じものについて、
/// 条件ごとの位置を返す。範囲の外は探さない。
///
/// 事前：範囲の文書が作成済みである。事後：文書も記録も変わらない。
/// 文書は 1 件ずつ読み、読み終えた文書は持たない。
pub fn search_by_conditions<D: Documents>(
    documents: &D,
    paths: &[Path],
    conditions: &[SearchCondition],
) -> Result<Event, Failure> {
    require_range(paths)?;
    if conditions.is_empty() {
        return Err(arguments_invalid(
            "検索の条件が 1 つも無い",
            "条件を <JSON Pointer>=<JSON> の形で 1 つ以上指定する",
        ));
    }
    let mut matches = Vec::new();
    for path in paths {
        let document = read_document(documents, path)?;
        let value = parse_json(&document)?;
        let satisfied = conditions
            .iter()
            .all(|condition| value.pointer(condition.pointer.as_str()) == Some(&condition.value));
        if satisfied {
            matches.extend(conditions.iter().map(|condition| MatchedLocation {
                path: path.clone(),
                hash: document.hash().clone(),
                instance_location: condition.pointer.clone(),
                reason: None,
            }));
        }
    }
    Ok(Event::Found(SearchResult {
        range: paths.to_vec(),
        matches,
    }))
}

/// AI が問いで探した matches を受け取る。出どころ（範囲の中の path ・ prompt から写したハッシュ ・
/// 文書に在る instance location ・ 理由）を確かめて、通ったものを返す。
///
/// 事前：問いで探す prompt を返してある。事後：文書も記録も変わらない。
/// 失敗：範囲の外の path ・ 文書に無い instance location ・ 空の理由は `response_mismatch`、
/// ハッシュがいまの内容と違えば `hash_mismatch`。1 件でも違えば、何も返さない。
pub fn receive_matches<D: Documents>(
    documents: &D,
    paths: &[Path],
    response: &SearchResponse,
) -> Result<Event, Failure> {
    require_range(paths)?;
    if let Some(outside) = response
        .matches
        .iter()
        .find(|found| !paths.contains(&found.path))
    {
        return Err(Failure::new(
            ErrorCode::ResponseMismatch,
            outside.path.as_str(),
            format!("matches の path {} が、検索の範囲の外である", outside.path),
            "範囲の path だけを matches に書く response を作って、問いで探す prompt を依頼し直す",
        ));
    }
    let mut matches = Vec::with_capacity(response.matches.len());
    for path in paths {
        let wanted: Vec<&ResponseMatch> = response
            .matches
            .iter()
            .filter(|found| &found.path == path)
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let document = read_document(documents, path)?;
        let value = parse_json(&document)?;
        for found in wanted {
            check_origin(&document, &value, found)?;
        }
    }
    // 返す並びは、response の並びのまま。
    for found in &response.matches {
        matches.push(MatchedLocation {
            path: found.path.clone(),
            hash: found.hash.clone(),
            instance_location: found.instance_location.clone(),
            reason: Some(found.reason.clone()),
        });
    }
    Ok(Event::Found(SearchResult {
        range: paths.to_vec(),
        matches,
    }))
}

fn check_origin(document: &Document, value: &Value, found: &ResponseMatch) -> Result<(), Failure> {
    document.verify_hash(&found.hash)?;
    if value.pointer(found.instance_location.as_str()).is_none() {
        return Err(Failure::new(
            ErrorCode::ResponseMismatch,
            document.path().as_str(),
            format!(
                "matches の instance location {:?} が、{} に無い",
                found.instance_location.as_str(),
                document.path()
            ),
            "文書に在る instance location だけを matches に書く response を作って、問いで探す prompt を依頼し直す",
        )
        .with_instance_location(found.instance_location.clone()));
    }
    if found.reason.is_empty() {
        return Err(Failure::new(
            ErrorCode::ResponseMismatch,
            document.path().as_str(),
            format!(
                "matches の理由が空である（{} の {:?}）",
                document.path(),
                found.instance_location.as_str()
            ),
            "問いに合う理由を reason に書いた response を作って、同じコマンドをもう一度実行する",
        ));
    }
    Ok(())
}
