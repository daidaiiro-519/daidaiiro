//! 試験用の port の代役（メモリ上）。遅い ・ 外部に触る port の代わりに使う。
//! 本物の実装との食い違いは、adapters の試験（代役を使わない試験）が見つける。

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use semantic_agent_schema_domain::{
    Concrete, ContentHash, Document, ErrorCode, Failure, GenerationRequest, ImprovementRequest,
    JudgedBaseline, Judgment, JudgmentId, JudgmentRequest, JudgmentTarget, Operation, OperationId,
    OperationKind, OperationRecord, Path, Pointer, PromptPair, Reason, SchemaDefinition, Timestamp,
    UnconfirmedIntent, UpdateRequest, Violation, WriteIntent, ids, judgment_targets,
};
use serde_json::{Value, json};

use crate::ports::{
    Clock, Documents, Patched, Patcher, PromptTexts, Records, Schemas, Validator, WriteLock,
};

fn injected(what: &str) -> Failure {
    Failure::new(
        ErrorCode::RecordUnavailable,
        "",
        format!("注入した失敗：{what}"),
        "試験の注入を外す",
    )
}

/// 失敗を起こす段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 一時ファイルの書き込みの直後（fsync で失敗する）。
    AfterTemporaryWrite,
    /// 名前の変更の前（名前の変更で失敗する）。
    BeforeRename,
}

/// メモリ上の文書。`files` が文書、`temporaries` が一時ファイル。
#[derive(Debug, Default)]
pub struct MemDocuments {
    pub files: BTreeMap<String, Vec<u8>>,
    pub temporaries: BTreeMap<String, Vec<u8>>,
    pub fail_at: Option<Stage>,
}

impl Documents for MemDocuments {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        Ok(self.files.get(path.as_str()).cloned())
    }

    fn write_temporary(&mut self, path: &Path, content: &[u8]) -> Result<(), Failure> {
        self.temporaries
            .insert(path.as_str().to_owned(), content.to_vec());
        Ok(())
    }

    fn sync_temporary(&mut self, _path: &Path) -> Result<(), Failure> {
        match self.fail_at {
            Some(Stage::AfterTemporaryWrite) => Err(injected("一時ファイルの書き込みの後")),
            Some(Stage::BeforeRename) | None => Ok(()),
        }
    }

    fn rename_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        match self.fail_at {
            Some(Stage::BeforeRename) => Err(injected("名前の変更の前")),
            Some(Stage::AfterTemporaryWrite) | None => {
                let content = self
                    .temporaries
                    .remove(path.as_str())
                    .ok_or_else(|| injected("一時ファイルが無い"))?;
                self.files.insert(path.as_str().to_owned(), content);
                Ok(())
            }
        }
    }

    fn remove_temporary(&mut self, path: &Path) -> Result<(), Failure> {
        self.temporaries.remove(path.as_str());
        Ok(())
    }
}

/// 最初に読んだあと、`rival_from` 回目の読み取りから、別の書き手が書いた内容を返す Documents。
/// 「最初に読んだあとに、別の書き手が先に書いた」状態を、1つの順に固定する。書き込みは `inner` へ届く。
#[derive(Debug)]
pub struct RacingDocuments {
    pub inner: MemDocuments,
    /// 別の書き手が書いた内容。
    pub rival: Vec<u8>,
    /// 何回目の読み取りから `rival` を返すか（0 から数える）。
    pub rival_from: usize,
    reads: AtomicUsize,
}

impl RacingDocuments {
    pub fn new(inner: MemDocuments, rival: Vec<u8>, rival_from: usize) -> Self {
        Self {
            inner,
            rival,
            rival_from,
            reads: AtomicUsize::new(0),
        }
    }
}

impl Documents for RacingDocuments {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, Failure> {
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        if read >= self.rival_from {
            return Ok(Some(self.rival.clone()));
        }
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

/// ロックの取得と解放を、起きた順に残す WriteLock の代役。
#[derive(Debug, Default)]
pub struct MemLock {
    pub events: Arc<Mutex<Vec<&'static str>>>,
}

/// 落とすと、解放を残すガード。
#[derive(Debug)]
pub struct MemGuard {
    events: Arc<Mutex<Vec<&'static str>>>,
}

impl Drop for MemGuard {
    fn drop(&mut self) {
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push("released");
    }
}

impl WriteLock for MemLock {
    type Guard = MemGuard;

    fn acquire(&self) -> Result<Self::Guard, Failure> {
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push("acquired");
        Ok(MemGuard {
            events: Arc::clone(&self.events),
        })
    }
}

impl MemLock {
    /// 取得と解放の並び。
    pub fn sequence(&self) -> Vec<&'static str> {
        self.events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// 記録の 1 行ぶん。
#[derive(Debug, Clone)]
pub struct Entry {
    pub intent: WriteIntent,
    pub at: Timestamp,
    pub confirmed_at: Option<Timestamp>,
}

/// 追記した検証の 1 行ぶん。参照は判定の id で持つ（判定の複製は持たない）。
#[derive(Debug, Clone)]
pub struct OperationRow {
    pub operation: Operation,
    pub at: Timestamp,
}

/// メモリ上の記録。`fail_confirmation` なら、確定の行を書くときに失敗する。
/// `judgments` は判定の置き場で、検証の行は判定の id で引く。`order` は操作を追記した順。
#[derive(Debug, Default)]
pub struct MemRecords {
    pub entries: Vec<Entry>,
    pub operations: Vec<OperationRow>,
    pub judgments: Vec<Judgment>,
    /// 判定した時点の内容。ハッシュごとに 1 件。
    pub contents: BTreeMap<String, Vec<u8>>,
    pub order: Vec<OperationId>,
    pub fail_confirmation: bool,
    /// 払い出した通し番号の最後。
    pub issued_sequence: u64,
}

impl MemRecords {
    fn remember(&mut self, id: &OperationId) {
        if !self.order.contains(id) {
            self.order.push(id.clone());
        }
    }

    fn judgment_by_id(&self, id: &JudgmentId) -> Option<&Judgment> {
        self.judgments.iter().find(|judgment| &judgment.id() == id)
    }
}

impl Records for MemRecords {
    fn next_sequence(&mut self) -> Result<u64, Failure> {
        self.issued_sequence += 1;
        Ok(self.issued_sequence)
    }

    fn write_intent(&mut self, intent: &WriteIntent, at: Timestamp) -> Result<(), Failure> {
        let exists = self
            .entries
            .iter()
            .any(|entry| entry.intent.id == intent.id);
        if exists {
            return Err(injected("同じ操作の id が在る"));
        }
        self.remember(&intent.id);
        self.entries.push(Entry {
            intent: intent.clone(),
            at,
            confirmed_at: None,
        });
        Ok(())
    }

    fn write_confirmation(&mut self, id: &OperationId, at: Timestamp) -> Result<(), Failure> {
        if self.fail_confirmation {
            return Err(injected("確定の行の書き込み"));
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| &entry.intent.id == id)
            .ok_or_else(|| injected("意図が無い"))?;
        entry.confirmed_at = Some(at);
        Ok(())
    }

    fn append_operation(
        &mut self,
        operation: &Operation,
        judgments: &[Judgment],
        document: &Document,
        at: Timestamp,
    ) -> Result<(), Failure> {
        let missing: Vec<String> = operation
            .judgments()
            .iter()
            .filter(|id| {
                !judgments.iter().any(|new| &new.id() == *id) && self.judgment_by_id(id).is_none()
            })
            .map(ToString::to_string)
            .collect();
        if !missing.is_empty() {
            return Err(Failure::new(
                ErrorCode::ResponseMismatch,
                operation.path().as_str(),
                format!("検証が参照する判定が、渡された判定にも記録にも無い：{missing:?}"),
                "新しく受け取った判定は judgments に含め、それ以外は記録に在る判定だけを参照する",
            ));
        }
        self.remember(operation.id());
        self.judgments.extend_from_slice(judgments);
        self.contents
            .entry(document.hash().as_str().to_owned())
            .or_insert_with(|| document.content().to_vec());
        self.operations.push(OperationRow {
            operation: operation.clone(),
            at,
        });
        Ok(())
    }

    fn find_judgment(&self, target: &JudgmentTarget) -> Result<Option<Judgment>, Failure> {
        Ok(self
            .judgments
            .iter()
            .rev()
            .find(|judgment| judgment.target() == target)
            .cloned())
    }

    fn find_operation(&self, id: &OperationId) -> Result<OperationRecord, Failure> {
        if let Some(entry) = self.entries.iter().find(|entry| &entry.intent.id == id) {
            return Ok(OperationRecord {
                id: entry.intent.id.clone(),
                kind: entry.intent.kind,
                path: entry.intent.path.clone(),
                schema_id: entry.intent.schema_id.clone(),
                concrete_hash: entry.intent.concrete_hash.clone(),
                document_hash: entry.intent.content_hash.clone(),
                at: entry.at,
                intent_hash: Some(entry.intent.content_hash.clone()),
                confirmed_at: entry.confirmed_at,
                changes: entry.intent.changes.clone(),
                violations: Vec::new(),
                judgments: Vec::new(),
                unjudged: Vec::new(),
            });
        }
        let row = self
            .operations
            .iter()
            .find(|row| row.operation.id() == id)
            .ok_or_else(|| {
                Failure::new(
                    ErrorCode::OperationNotFound,
                    "",
                    format!("操作 {id} が記録に無い"),
                    "log で記録に在る操作を確かめる",
                )
            })?;
        let operation = &row.operation;
        Ok(OperationRecord {
            id: id.clone(),
            kind: operation.kind(),
            path: operation.path().clone(),
            schema_id: operation.schema_id().to_owned(),
            concrete_hash: operation.concrete_hash().clone(),
            document_hash: operation.document_hash().clone(),
            at: row.at,
            intent_hash: None,
            confirmed_at: None,
            changes: Vec::new(),
            violations: operation.violations().to_vec(),
            judgments: operation
                .judgments()
                .iter()
                .filter_map(|judgment_id| self.judgment_by_id(judgment_id).cloned())
                .collect(),
            unjudged: operation.unjudged_pairs().to_vec(),
        })
    }

    fn list_operations(
        &self,
        paths: &[Path],
        locations: &[Pointer],
        limit: Option<usize>,
    ) -> Result<Vec<OperationRecord>, Failure> {
        let newest_first = self.order.iter().rev();
        let mut found = Vec::new();
        for id in newest_first {
            let operation = self.find_operation(id)?;
            let on_path = paths.is_empty() || paths.contains(&operation.path);
            let at_location = locations.is_empty()
                || operation
                    .changes
                    .iter()
                    .any(|change| locations.contains(change.instance_location()));
            if on_path && at_location {
                found.push(operation);
            }
        }
        found.truncate(limit.unwrap_or(usize::MAX));
        Ok(found)
    }

    fn latest_judgments(
        &self,
        path: &Path,
        locations: &[Pointer],
    ) -> Result<Vec<Judgment>, Failure> {
        let mut latest: Vec<Judgment> = Vec::new();
        for judgment in self.judgments.iter().rev() {
            let target = judgment.target();
            let wanted = target.path() == path && locations.contains(target.instance_location());
            let seen = latest
                .iter()
                .any(|kept| kept.target().instance_location() == target.instance_location());
            if wanted && !seen {
                latest.push(judgment.clone());
            }
        }
        Ok(latest)
    }

    fn last_change_reason(
        &self,
        path: &Path,
        location: &Pointer,
    ) -> Result<Option<Reason>, Failure> {
        Ok(self
            .entries
            .iter()
            .rev()
            .filter(|entry| entry.confirmed_at.is_some() && &entry.intent.path == path)
            .find_map(|entry| {
                entry
                    .intent
                    .changes
                    .iter()
                    .rev()
                    .find(|change| change.instance_location() == location)
                    .map(|change| change.reason().clone())
            }))
    }

    fn operation_setting(
        &self,
        path: &Path,
        hash: &ContentHash,
    ) -> Result<Option<OperationRecord>, Failure> {
        let setting = self.entries.iter().rev().find(|entry| {
            entry.confirmed_at.is_some()
                && &entry.intent.path == path
                && &entry.intent.content_hash == hash
                && matches!(
                    entry.intent.kind,
                    OperationKind::Create | OperationKind::Update
                )
        });
        setting
            .map(|entry| self.find_operation(&entry.intent.id))
            .transpose()
    }

    fn last_judged(&self, path: &Path) -> Result<Option<JudgedBaseline>, Failure> {
        let last = self.operations.iter().rev().find(|row| {
            row.operation.kind() == OperationKind::Judge && row.operation.path() == path
        });
        let Some(row) = last else {
            return Ok(None);
        };
        let content = self
            .contents
            .get(row.operation.document_hash().as_str())
            .cloned()
            .unwrap_or_default();
        Ok(Some(JudgedBaseline {
            operation: self.find_operation(row.operation.id())?,
            content,
        }))
    }

    fn judgments_of_concrete(&self, concrete: &ContentHash) -> Result<Vec<Judgment>, Failure> {
        let mut found: Vec<Judgment> = Vec::new();
        for row in &self.operations {
            if row.operation.concrete_hash() != concrete {
                continue;
            }
            for id in row.operation.judgments() {
                let judgment = self.judgment_by_id(id);
                if let Some(judgment) = judgment.filter(|j| !found.contains(j)) {
                    found.push(judgment.clone());
                }
            }
        }
        Ok(found)
    }

    fn content_of(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, Failure> {
        Ok(self.contents.get(hash.as_str()).cloned())
    }

    fn unconfirmed_intents(&self) -> Result<Vec<UnconfirmedIntent>, Failure> {
        Ok(self
            .entries
            .iter()
            .filter(|entry| entry.confirmed_at.is_none())
            .map(|entry| UnconfirmedIntent {
                id: entry.intent.id.clone(),
                kind: entry.intent.kind,
                path: entry.intent.path.clone(),
                content_hash: entry.intent.content_hash.clone(),
                at: entry.at,
            })
            .collect())
    }
}

/// 決めた結果を返す Validator。
#[derive(Debug, Default)]
pub struct StubValidator {
    pub violations: Vec<Violation>,
    pub pairs: Vec<PromptPair>,
    /// Concrete（Abstract に従う文書）を評価したときの組。
    pub concrete_pairs: Vec<PromptPair>,
}

impl Validator for StubValidator {
    fn check(&self, _schema_id: &str, _document: &Document) -> Result<Vec<Violation>, Failure> {
        Ok(self.violations.clone())
    }

    fn evaluate(&self, schema_id: &str, _document: &Document) -> Result<Vec<PromptPair>, Failure> {
        match schema_id == ids::ABSTRACT {
            true => Ok(self.concrete_pairs.clone()),
            false => Ok(self.pairs.clone()),
        }
    }
}

/// `$id` からスキーマを返す Schemas。
#[derive(Debug, Default)]
pub struct MemSchemas {
    pub schemas: HashMap<String, String>,
}

impl Schemas for MemSchemas {
    fn definition(&self, schema_id: &str) -> Result<SchemaDefinition, Failure> {
        self.schemas
            .get(schema_id)
            .map(|content| SchemaDefinition::new(schema_id.to_owned(), content.clone()))
            .ok_or_else(|| {
                Failure::new(
                    ErrorCode::SchemaNotFound,
                    schema_id,
                    format!("{schema_id} のスキーマが無い"),
                    "スキーマを置く",
                )
            })
    }

    fn referenced_definitions(&self, _schema_id: &str) -> Result<Vec<SchemaDefinition>, Failure> {
        Ok(Vec::new())
    }
}

/// 決めた結果を返す Patcher。
#[derive(Debug)]
pub struct StubPatcher(pub Result<Patched, Failure>);

impl Patcher for StubPatcher {
    fn apply(&self, _content: &[u8], _patch: &str) -> Result<Patched, Failure> {
        self.0.clone()
    }
}

/// 決めた時刻を返す Clock。
#[derive(Debug)]
pub struct FixedClock(pub Timestamp);

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

pub const MEMO: &str = "urn:example:memo:v1";

fn rule(id: &str) -> Value {
    json!({"id": id, "rule": "r", "why": "w",
        "related_fields": [], "bad": [{"value": "z"}], "good": [{"value": "x"}]})
}

/// 題名に rule `title-short` を持つ具体スキーマ。
pub fn memo_schema() -> Value {
    json!({
        "$schema": ids::ABSTRACT,
        "$id": MEMO,
        "type": "object",
        "properties": {
            "title": {
                "type": "string",
                "title": "題名",
                "x-prompt": {"meaning": "メモの題名", "rules": [rule("title-short")]}
            }
        },
        "x-prompt": {"meaning": "メモ 1 件", "rules": []}
    })
}

/// 題名が `title` のメモ。
pub fn memo(title: &str) -> Vec<u8> {
    json!({"$schema": MEMO, "title": title})
        .to_string()
        .into_bytes()
}

/// 題名の x-prompt が当たった組。
pub fn title_pair() -> PromptPair {
    PromptPair::new(
        format!("{MEMO}#/properties/title"),
        Pointer::new("/title").unwrap(),
    )
}

/// Abstract の代役。Concrete の題名に rule `concrete-title` を持つ。
pub fn abstract_stub() -> Value {
    json!({
        "$id": ids::ABSTRACT,
        "type": "object",
        "properties": {
            "title": {
                "type": "string",
                "x-prompt": {"meaning": "Concrete の題名", "rules": [rule("concrete-title")]}
            }
        },
        "x-prompt": {"meaning": "Concrete 1 件", "rules": []}
    })
}

/// Concrete のファイルの path（working tree からの相対）。
pub const CONCRETE_PATH: &str = "schemas/memo.json";

/// Concrete の題名の x-prompt が当たった組。
pub fn concrete_title_pair() -> PromptPair {
    PromptPair::new(
        format!("{}#/properties/title", ids::ABSTRACT),
        Pointer::new("/title").unwrap(),
    )
}

/// Concrete のファイルの内容。Abstract に従い、題名を持つ。
pub fn concrete_file(title: &str) -> Vec<u8> {
    json!({"$schema": ids::ABSTRACT, "$id": MEMO, "title": title})
        .to_string()
        .into_bytes()
}

/// 文書の題名の rule の対象。
pub fn title_target(content: &[u8]) -> JudgmentTarget {
    let concrete = Concrete::new(&memo_schema(), &[]).unwrap();
    let document = Document::new(Path::new("memo.json").unwrap(), content.to_vec());
    let pairs = concrete.pairs(&[title_pair()]);
    judgment_targets(&concrete, &document, pairs).unwrap()[0]
        .1
        .clone()
}

/// 材料を JSON の文字列にして返す PromptTexts。文面でなく、渡された材料を確かめるために使う。
#[derive(Debug, Default)]
pub struct JsonTexts;

impl PromptTexts for JsonTexts {
    fn generation_request(&self, request: &GenerationRequest) -> Result<String, Failure> {
        Ok(request.to_json().to_string())
    }

    fn judgment_request(&self, request: &JudgmentRequest) -> Result<String, Failure> {
        Ok(request.to_json().to_string())
    }

    fn update_request(&self, request: &UpdateRequest) -> Result<String, Failure> {
        Ok(request.to_json().to_string())
    }

    fn improvement_request(&self, request: &ImprovementRequest) -> Result<String, Failure> {
        Ok(request.to_json().to_string())
    }
}

/// 材料を text に直した JSON の値。
pub fn material(prompt_json: &Value) -> Value {
    prompt_json["text"]
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null)
}

/// ユースケースに渡す port の一式。
pub struct World {
    pub documents: MemDocuments,
    pub validator: StubValidator,
    pub schemas: MemSchemas,
    pub texts: JsonTexts,
    pub patcher: StubPatcher,
    pub records: MemRecords,
    pub clock: FixedClock,
    pub lock: MemLock,
}

impl World {
    /// メモの具体スキーマと、patch と judgment-response のスキーマを持つ世界。
    pub fn new() -> Self {
        let mut schemas = MemSchemas::default();
        schemas
            .schemas
            .insert(MEMO.to_owned(), memo_schema().to_string());
        schemas
            .schemas
            .insert(ids::ABSTRACT.to_owned(), abstract_stub().to_string());
        schemas.schemas.insert(
            ids::PATCH.to_owned(),
            json!({"$id": ids::PATCH}).to_string(),
        );
        schemas.schemas.insert(
            ids::JUDGMENT_RESPONSE.to_owned(),
            json!({"$id": ids::JUDGMENT_RESPONSE}).to_string(),
        );
        schemas.schemas.insert(
            ids::SEARCH_RESPONSE.to_owned(),
            json!({"$id": ids::SEARCH_RESPONSE}).to_string(),
        );
        Self {
            documents: MemDocuments::default(),
            validator: StubValidator {
                violations: Vec::new(),
                pairs: vec![title_pair()],
                concrete_pairs: Vec::new(),
            },
            schemas,
            texts: JsonTexts,
            patcher: StubPatcher(Err(injected("patch を決めていない"))),
            records: MemRecords::default(),
            clock: FixedClock(Timestamp(1_700_000_000)),
            lock: MemLock::default(),
        }
    }
}

/// 成り立たなかった条件の名前の一覧。空なら、すべて成り立った。
pub fn unmet(conditions: &[(&str, bool)]) -> Vec<String> {
    conditions
        .iter()
        .filter(|(_, held)| !held)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}
