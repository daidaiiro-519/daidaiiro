//! ツールの一覧と、ツールの引数 → 引数の JSON（arguments.schema.json の形）への直し方。
//! ツールの一覧は、この 1 か所から組む。引数の形の正本は published-language/arguments.schema.json で、
//! ここは名前の対応（path → paths ・ schemaId → schema）と、値の包み方だけを持つ。

use serde_json::{Map, Value, json};

/// 引数の値の形。
#[derive(Clone, Copy)]
enum Shape {
    Text,
    Texts,
    /// JSON の値（オブジェクト ・ 配列）か、JSON の文字列。
    Json,
    Bool,
    Integer,
    /// `{pointer, value}` の並び。
    Conditions,
}

struct Param {
    name: &'static str,
    shape: Shape,
    required: bool,
    description: &'static str,
}

const fn param(
    name: &'static str,
    shape: Shape,
    required: bool,
    description: &'static str,
) -> Param {
    Param {
        name,
        shape,
        required,
        description,
    }
}

const SCHEMAS: Param = param(
    "schemas",
    Shape::Texts,
    true,
    "Concrete のスキーマを置いたディレクトリ（working tree の根からの相対）。複数渡せる",
);

pub struct ToolSpec {
    pub name: &'static str,
    description: &'static str,
    params: &'static [Param],
}

pub const TOOLS: [ToolSpec; 11] = [
    ToolSpec {
        name: "create",
        description: "JSON ドキュメントを作る。json があれば、その内容を検証して書く。json が無く schemaId があれば、作成の依頼（AI が作る JSON ドキュメントの形と手順）を返す",
        params: &[
            param(
                "path",
                Shape::Text,
                true,
                "作る JSON ドキュメントの path（working tree の根からの相対）",
            ),
            SCHEMAS,
            param(
                "json",
                Shape::Json,
                false,
                "作る JSON ドキュメントの内容（JSON のオブジェクト）。作成の依頼に従って作る",
            ),
            param(
                "reason",
                Shape::Text,
                false,
                "json があるとき、作る理由（1 文字以上。必須）。すべての位置の変更に付く",
            ),
            param(
                "schemaId",
                Shape::Text,
                false,
                "json が無いとき、作る JSON ドキュメントが従う Concrete の $id",
            ),
        ],
    },
    ToolSpec {
        name: "describe",
        description: "生成の依頼を返す。作る JSON ドキュメントが従う Concrete から、文書の目的と、位置ごとの x-prompt を 1 回ずつ並べる。記録しない",
        params: &[
            param(
                "path",
                Shape::Text,
                true,
                "作る JSON ドキュメントの path（working tree の根からの相対）",
            ),
            SCHEMAS,
            param(
                "schemaId",
                Shape::Text,
                true,
                "作る JSON ドキュメントが従う Concrete の $id",
            ),
        ],
    },
    ToolSpec {
        name: "improve",
        description: "x-prompt の改善の依頼を返す。いまの Concrete について、判定でつまずいた位置（Concrete の violated と、従う文書の unverified）を集め、位置ごとのいまの rule と一緒に並べる。記録しない",
        params: &[
            SCHEMAS,
            param("schemaId", Shape::Text, true, "改善する Concrete の $id"),
        ],
    },
    ToolSpec {
        name: "update",
        description: "JSON ドキュメントを JSON Patch で更新する。patch があれば適用して検証する。patch が無ければ、直す依頼（直す位置 ・ 違反 ・ rule）を返す",
        params: &[
            param(
                "path",
                Shape::Text,
                true,
                "更新する JSON ドキュメントの path",
            ),
            SCHEMAS,
            param(
                "patch",
                Shape::Json,
                false,
                "JSON Patch（RFC 6902 の配列）。直す依頼に従って作る",
            ),
        ],
    },
    ToolSpec {
        name: "validate",
        description: "JSON ドキュメントを検証する。judgments があれば、AI の判定を記録する。semantic が true なら、判定の依頼を返す。どちらも無ければ、機械的に検証する",
        params: &[
            param(
                "paths",
                Shape::Texts,
                true,
                "検証する JSON ドキュメントの path。judgments と semantic のときは 1 つ",
            ),
            SCHEMAS,
            param(
                "judgments",
                Shape::Json,
                false,
                "判定の response（contentHash と judgments を持つ JSON）。判定の依頼に従って作る",
            ),
            param(
                "semantic",
                Shape::Bool,
                false,
                "true なら、判定の依頼を返す",
            ),
        ],
    },
    ToolSpec {
        name: "judge",
        description: "AI の判定を記録する。判定の response（contentHash と judgments）を受け取り、いまの評価で特定できる組の判定を、理由つきで保存する",
        params: &[
            param(
                "path",
                Shape::Text,
                true,
                "判定した JSON ドキュメントの path",
            ),
            SCHEMAS,
            param(
                "judgments",
                Shape::Json,
                true,
                "判定の response（contentHash と judgments を持つ JSON）。判定の依頼に従って作る",
            ),
        ],
    },
    ToolSpec {
        name: "search",
        description: "JSON ドキュメントを探す。where があれば、条件に合う値を探す。semantic が true なら、question で探す依頼を返す。matches があれば、探した結果を受け取る",
        params: &[
            param(
                "paths",
                Shape::Texts,
                true,
                "探す範囲の JSON ドキュメントの path",
            ),
            param(
                "where",
                Shape::Conditions,
                false,
                "条件の並び。各要素は {\"pointer\": JSON Pointer, \"value\": JSON の値}",
            ),
            param(
                "matches",
                Shape::Json,
                false,
                "探した結果の response。探す依頼に従って作る",
            ),
            param(
                "semantic",
                Shape::Bool,
                false,
                "true なら、question で探す依頼を返す",
            ),
            param("question", Shape::Text, false, "semantic のときの問い"),
        ],
    },
    ToolSpec {
        name: "log",
        description: "操作の記録を新しい順に返す。operation があれば、その 1 件を返す",
        params: &[
            param(
                "path",
                Shape::Text,
                false,
                "絞る JSON ドキュメントの path（無ければすべて）",
            ),
            param(
                "operation",
                Shape::Text,
                false,
                "<command>:<id> の形で 1 件を指す（例: create:1）。指すときは path と limit を渡さない",
            ),
            param("limit", Shape::Integer, false, "返す件数の上限"),
        ],
    },
    ToolSpec {
        name: "history",
        description: "操作の記録を新しい順に返す。change は変更の理由と、judgment は判定の理由 ・ 判定した値と一緒に返す。いまのファイルが最後に記録した内容と違えば、記録の無い変更として示す。記録しない",
        params: &[
            param(
                "path",
                Shape::Text,
                false,
                "絞る JSON ドキュメントの path（無ければすべて）",
            ),
            param(
                "location",
                Shape::Texts,
                false,
                "絞る instance location（JSON Pointer）の並び。その位置の change と判定だけを返す",
            ),
            param(
                "operation",
                Shape::Text,
                false,
                "<種類>:<番号> の形で 1 件を指す（例: update:3、判定は judge:5）。指すときは path ・ location ・ limit を渡さない",
            ),
            param("limit", Shape::Integer, false, "返す件数の上限"),
        ],
    },
    ToolSpec {
        name: "review",
        description: "最後のコミットからの変更を確認する。変わった位置ごとの前 ・ 後 ・ 変更の理由 ・ 操作の番号 ・ 直した violated ・ いまの判定と理由を、文書をまるごと描いた HTML の 1 枚にして書き出す。記録しない",
        params: &[
            param(
                "paths",
                Shape::Texts,
                true,
                "確認する JSON ドキュメントの path",
            ),
            SCHEMAS,
            param(
                "designSystem",
                Shape::Text,
                true,
                "デザインシステムの JSON の path",
            ),
            param(
                "out",
                Shape::Text,
                true,
                "HTML を書き出すディレクトリ。入力と重ならない所",
            ),
        ],
    },
    ToolSpec {
        name: "render",
        description: "JSON ドキュメントを、デザインシステムに従って HTML に描く",
        params: &[
            param("paths", Shape::Texts, true, "描く JSON ドキュメントの path"),
            SCHEMAS,
            param(
                "designSystem",
                Shape::Text,
                true,
                "デザインシステムの JSON の path",
            ),
            param(
                "out",
                Shape::Text,
                true,
                "HTML を書き出すディレクトリ。入力と重ならない所",
            ),
        ],
    },
];

impl Param {
    fn schema(&self) -> Value {
        let mut shape = match self.shape {
            Shape::Text => json!({"type": "string"}),
            Shape::Texts => json!({"type": "array", "items": {"type": "string"}}),
            Shape::Json => json!({"type": ["object", "array", "string"]}),
            Shape::Bool => json!({"type": "boolean"}),
            Shape::Integer => json!({"type": "integer", "minimum": 1}),
            Shape::Conditions => json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"pointer": {"type": "string"}, "value": {}},
                    "required": ["pointer", "value"]
                }
            }),
        };
        if let Some(object) = shape.as_object_mut() {
            object.insert("description".to_owned(), json!(self.description));
        }
        shape
    }
}

impl ToolSpec {
    pub fn description(&self) -> &'static str {
        self.description
    }

    /// 引数ごとに `properties` を公開する入力のスキーマ。
    pub fn input_schema(&self) -> Map<String, Value> {
        let properties: Map<String, Value> = self
            .params
            .iter()
            .map(|param| (param.name.to_owned(), param.schema()))
            .collect();
        let required: Vec<&str> = self
            .params
            .iter()
            .filter(|param| param.required)
            .map(|param| param.name)
            .collect();
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(properties));
        schema.insert("required".to_owned(), json!(required));
        schema
    }

    /// ツールの引数を、CLI の argv → 引数 JSON と同じ形（`command` ・ `semantic` を足したもの）に直す。
    /// 知らない引数は、名前のまま渡す（検査が rejected にする）。
    pub fn arguments(&self, given: &Map<String, Value>) -> Map<String, Value> {
        let mut arguments = Map::new();
        let command = self.name;
        arguments.insert("command".to_owned(), json!(command));
        let mut semantic = false;
        for (key, value) in given {
            match key.as_str() {
                "path" if !given.contains_key("paths") => {
                    arguments.insert("paths".to_owned(), json!([value]));
                }
                "schemaId" => {
                    arguments.insert("schema".to_owned(), value.clone());
                    semantic |= command == "create" && !given.contains_key("json");
                }
                // 値は JSON の値か文字列で受け、検査へは文字列で渡す（コマンド行の --json と同じ形）。
                "json" | "patch" | "judgments" | "matches" => {
                    arguments.insert(key.clone(), text_of(value));
                }
                "semantic" => semantic |= value != &Value::Bool(false),
                _ => {
                    arguments.insert(key.clone(), value.clone());
                }
            }
        }
        semantic |= command == "update" && !given.contains_key("patch");
        if semantic {
            arguments.insert("semantic".to_owned(), json!(true));
        }
        arguments
    }
}

fn text_of(value: &Value) -> Value {
    match value {
        Value::String(_) => value.clone(),
        other => Value::String(other.to_string()),
    }
}

pub fn find(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}
