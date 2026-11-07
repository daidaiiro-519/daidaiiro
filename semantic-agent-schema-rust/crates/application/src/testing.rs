//! 試験用の port の代役（メモリ上）。遅い ・ 外部に触る port の代わりに使う。
//! 本物の実装との食い違いは、adapters の試験（代役を使わない試験）が見つける。

use std::collections::{BTreeMap, HashMap};

use semantic_agent_schema_domain::{
    Concrete, Document, ErrorCode, Failure, Intent, Judgment, OperationId, Path, Pointer,
    PromptPair, SchemaDefinition, StoredOperation, Subject, Timestamp, UnconfirmedIntent,
    Validation, Violation, ids, subjects,
};
use serde_json::{Value, json};

use crate::ports::{Clock, Documents, Patched, Patcher, Records, Schemas, Validator};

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

/// 記録の 1 行ぶん。
#[derive(Debug, Clone)]
pub struct Entry {
    pub intent: Intent,
    pub at: Timestamp,
    pub confirmed_at: Option<Timestamp>,
}

/// メモリ上の記録。`fail_confirmation` なら、確定の行を書くときに失敗する。
#[derive(Debug, Default)]
pub struct MemRecords {
    pub entries: Vec<Entry>,
    pub judgments: Vec<Judgment>,
    pub fail_confirmation: bool,
}

impl Records for MemRecords {
    fn write_intent(&mut self, intent: &Intent, at: Timestamp) -> Result<(), Failure> {
        let exists = self
            .entries
            .iter()
            .any(|entry| entry.intent.id == intent.id);
        if exists {
            return Err(injected("同じ操作の id が在る"));
        }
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

    fn append_validation(
        &mut self,
        _validation: &Validation,
        judgments: &[Judgment],
        _model: &str,
        _at: Timestamp,
    ) -> Result<(), Failure> {
        self.judgments.extend_from_slice(judgments);
        Ok(())
    }

    fn find(&self, subject: &Subject) -> Result<Option<Judgment>, Failure> {
        Ok(self
            .judgments
            .iter()
            .rev()
            .find(|judgment| judgment.subject() == subject)
            .cloned())
    }

    fn operation(&self, id: &OperationId) -> Result<StoredOperation, Failure> {
        let entry = self
            .entries
            .iter()
            .find(|entry| &entry.intent.id == id)
            .ok_or_else(|| injected("操作が無い"))?;
        Ok(StoredOperation {
            id: entry.intent.id.clone(),
            kind: entry.intent.kind,
            path: entry.intent.path.clone(),
            document_hash: entry.intent.content_hash.clone(),
            at: entry.at,
            intent_hash: Some(entry.intent.content_hash.clone()),
            confirmed_at: entry.confirmed_at,
            changes: entry.intent.changes.clone(),
            violations: Vec::new(),
            judgments: Vec::new(),
        })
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
}

impl Validator for StubValidator {
    fn check(&self, _schema_id: &str, _document: &Document) -> Result<Vec<Violation>, Failure> {
        Ok(self.violations.clone())
    }

    fn evaluate(&self, _schema_id: &str, _document: &Document) -> Result<Vec<PromptPair>, Failure> {
        Ok(self.pairs.clone())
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
    json!({"id": id, "rule": "r", "why": "w", "check": "c",
        "related_fields": [], "bad": [], "good": [{"value": "x"}]})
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
                "x-prompt": {"meaning": "メモの題名", "when": "メモを書くとき", "rules": [rule("title-short")]}
            }
        },
        "x-prompt": {"meaning": "メモ 1 件", "when": "メモを残すとき", "rules": []}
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

/// 文書の題名の rule の対象。
pub fn title_subject(content: &[u8]) -> Subject {
    let concrete = Concrete::new(&memo_schema(), &[]).unwrap();
    let document = Document::new(Path::new("memo.json").unwrap(), content.to_vec());
    let pairs = concrete.pairs(&[title_pair()]);
    subjects(&concrete, &document, pairs).unwrap()[0].1.clone()
}

/// ユースケースに渡す port の一式。
pub struct World {
    pub documents: MemDocuments,
    pub validator: StubValidator,
    pub schemas: MemSchemas,
    pub patcher: StubPatcher,
    pub records: MemRecords,
    pub clock: FixedClock,
}

impl World {
    /// メモの具体スキーマと、patch と judgment-response のスキーマを持つ世界。
    pub fn new() -> Self {
        let mut schemas = MemSchemas::default();
        schemas
            .schemas
            .insert(MEMO.to_owned(), memo_schema().to_string());
        schemas.schemas.insert(
            ids::PATCH.to_owned(),
            json!({"$id": ids::PATCH}).to_string(),
        );
        schemas.schemas.insert(
            ids::JUDGMENT_RESPONSE.to_owned(),
            json!({"$id": ids::JUDGMENT_RESPONSE}).to_string(),
        );
        Self {
            documents: MemDocuments::default(),
            validator: StubValidator {
                violations: Vec::new(),
                pairs: vec![title_pair()],
            },
            schemas,
            patcher: StubPatcher(Err(injected("patch を決めていない"))),
            records: MemRecords::default(),
            clock: FixedClock(Timestamp(1_700_000_000)),
        }
    }
}
