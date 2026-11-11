//! 次にすることとして AI へ返す呼び出し。入口（Surface）ごとに、コマンド行か、ツールの呼び出しにする。
//! コマンド行の引数（--schemas）は、呼び出し側が渡す。

use semantic_agent_schema_domain::Path;

/// 入口の種類。次にすることの書き方を決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// コマンド行（実行ファイル semantic-agent-schema）。
    Cli,
    /// MCP のツール（実行ファイル semantic-agent-schema-mcp）。
    Mcp,
}

/// 呼び出しの引数の値 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// 決まった文字列。コマンド行ではそのまま、ツールの引数では JSON の文字列にする。
    Literal(String),
    /// JSON の値の書き方のまま（数など）。コマンド行ではそのまま、ツールの引数でもそのまま書く。
    Json(String),
    /// AI が埋める所。`<…>` で空けておく。コマンド行では `quoted` なら `'…'` で囲み、ツールの引数では JSON の値の位置にそのまま書く。
    Hole { text: String, quoted: bool },
}

impl Arg {
    pub fn literal(text: impl Into<String>) -> Self {
        Self::Literal(text.into())
    }

    pub fn json(text: impl Into<String>) -> Self {
        Self::Json(text.into())
    }

    /// 囲まずに書く空き（`--where <同じ条件>` ・ 位置引数の `<…>`）。
    pub fn hole(text: impl Into<String>) -> Self {
        Self::Hole {
            text: text.into(),
            quoted: false,
        }
    }

    /// `'…'` で囲む空き（`--json '<…>'`）。
    pub fn quoted_hole(text: impl Into<String>) -> Self {
        Self::Hole {
            text: text.into(),
            quoted: true,
        }
    }

    fn cli(&self) -> String {
        match self {
            Self::Literal(text) | Self::Json(text) => text.clone(),
            Self::Hole { text, quoted: true } => format!("'{text}'"),
            Self::Hole {
                text,
                quoted: false,
            } => text.clone(),
        }
    }

    fn mcp(&self) -> String {
        match self {
            Self::Literal(text) => serde_json::Value::String(text.clone()).to_string(),
            Self::Json(text) | Self::Hole { text, .. } => text.clone(),
        }
    }
}

/// 次にすることの呼び出し。コマンド（create ・ update など）と引数を持ち、入口ごとの文面にする。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    semantic: bool,
    command: &'static str,
    paths: Vec<Arg>,
    schemas: Vec<Arg>,
    /// フラグの名前（コマンド行の綴り）と値。
    flags: Vec<(&'static str, Arg)>,
    /// 名前を持たない引数のまとめ（`<直した引数>`）。
    free: Option<String>,
}

impl Call {
    pub fn new(command: &'static str) -> Self {
        Self {
            semantic: false,
            command,
            paths: Vec::new(),
            schemas: Vec::new(),
            flags: Vec::new(),
            free: None,
        }
    }

    #[must_use]
    pub fn semantic(mut self) -> Self {
        self.semantic = true;
        self
    }

    #[must_use]
    pub fn paths(mut self, paths: impl IntoIterator<Item = Arg>) -> Self {
        self.paths = paths.into_iter().collect();
        self
    }

    #[must_use]
    pub fn schemas(mut self, schemas: impl IntoIterator<Item = Arg>) -> Self {
        self.schemas = schemas.into_iter().collect();
        self
    }

    #[must_use]
    pub fn flag(mut self, name: &'static str, value: Arg) -> Self {
        self.flags.push((name, value));
        self
    }

    /// 名前を持たない引数のまとめ。
    #[must_use]
    pub fn free(mut self, text: impl Into<String>) -> Self {
        self.free = Some(text.into());
        self
    }

    /// 入口ごとの文面にする。
    pub fn render(&self, surface: Surface) -> String {
        match surface {
            Surface::Cli => self.cli(),
            Surface::Mcp => self.mcp(),
        }
    }

    fn cli(&self) -> String {
        let mut line = String::from(PROGRAM);
        if self.semantic {
            line.push_str(" semantic");
        }
        line.push(' ');
        line.push_str(self.command);
        for path in &self.paths {
            line.push(' ');
            line.push_str(&path.cli());
        }
        for schema in &self.schemas {
            line.push_str(" --schemas ");
            line.push_str(&schema.cli());
        }
        for (name, value) in &self.flags {
            line.push_str(" --");
            line.push_str(name);
            line.push(' ');
            line.push_str(&value.cli());
        }
        if let Some(free) = &self.free {
            line.push(' ');
            line.push_str(free);
        }
        line
    }

    fn mcp(&self) -> String {
        let tool = self.command.to_string();
        if let Some(free) = &self.free {
            return format!("呼ぶツール: {tool} ／ 引数: {free}");
        }
        let mut members: Vec<String> = Vec::new();
        let list = |args: &[Arg]| {
            let items: Vec<String> = args.iter().map(Arg::mcp).collect();
            format!("[{}]", items.join(","))
        };
        if !self.paths.is_empty() {
            // 1 つの文書を受けるツールは `path`、複数を受けるツールは `paths` で受ける。
            let single = matches!(self.command, "create" | "update" | "describe" | "judge");
            match (single, self.paths.as_slice()) {
                (true, [path]) => members.push(format!("\"path\":{}", path.mcp())),
                _ => members.push(format!("\"paths\":{}", list(&self.paths))),
            }
        }
        if !self.schemas.is_empty() {
            members.push(format!("\"schemas\":{}", list(&self.schemas)));
        }
        if self.semantic && matches!(self.command, "validate" | "search") {
            members.push("\"semantic\":true".to_owned());
        }
        for (name, value) in &self.flags {
            let key = match *name {
                "schema" => "schemaId",
                "design-system" => "designSystem",
                other => other,
            };
            // 空き（`<…>`）は JSON の値ではないので、キーとの間に空白を 1 つ置いて、そう見えるようにする。
            let gap = if matches!(value, Arg::Hole { .. }) {
                " "
            } else {
                ""
            };
            members.push(format!("\"{key}\":{gap}{}", value.mcp()));
        }
        format!("呼ぶツール: {tool} ／ 引数: {{{}}}", members.join(","))
    }
}

/// 呼び出し側の文脈。次にすることの呼び出しを組むのに使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextCommands {
    /// `--schemas` に渡されたディレクトリ。
    pub schema_directories: Vec<String>,
    /// 入口の種類。
    pub surface: Surface,
}

pub(crate) const PROGRAM: &str = "semantic-agent-schema";

impl NextCommands {
    fn schemas(&self) -> Vec<Arg> {
        self.schema_directories.iter().map(Arg::literal).collect()
    }

    fn call(&self, call: Call) -> String {
        call.render(self.surface)
    }

    /// 作成の response を渡す呼び出し。
    pub(crate) fn create(&self, path: &str) -> String {
        self.call(
            Call::new("create")
                .paths([Arg::literal(path)])
                .schemas(self.schemas())
                .flag(
                    "json",
                    Arg::quoted_hole("<response の形に従う JSON ドキュメント>"),
                )
                .flag("reason", Arg::quoted_hole("<作成の理由>")),
        )
    }

    /// 更新の response を渡す呼び出し。
    pub(crate) fn update(&self, path: &str) -> String {
        self.call(
            Call::new("update")
                .paths([Arg::literal(path)])
                .schemas(self.schemas())
                .flag(
                    "patch",
                    Arg::quoted_hole("<response の形に従う JSON Patch>"),
                ),
        )
    }

    /// 書いたあとに意味的な検証へ進む呼び出し。
    pub(crate) fn semantic_validate(&self, path: &str) -> String {
        self.call(
            Call::new("validate")
                .semantic()
                .paths([Arg::literal(path)])
                .schemas(self.schemas()),
        )
    }

    /// 更新の prompt の依頼（AI の判定の違反を直す）。
    pub(crate) fn semantic_update(&self, path: &str) -> String {
        self.call(
            Call::new("update")
                .semantic()
                .paths([Arg::literal(path)])
                .schemas(self.schemas()),
        )
    }

    /// 機械的な違反を JSON Patch で直す update の呼び出し。
    pub(crate) fn update_violated(&self, path: &str) -> String {
        self.call(
            Call::new("update")
                .paths([Arg::literal(path)])
                .schemas(self.schemas())
                .flag(
                    "patch",
                    Arg::quoted_hole("<violated の instance location を直す JSON Patch>"),
                ),
        )
    }

    /// 検索の response（matches）を渡す呼び出し。
    pub(crate) fn search_matches(&self, paths: &[Path]) -> String {
        self.call(
            Call::new("search")
                .paths(paths.iter().map(|path| Arg::literal(path.as_str())))
                .flag("matches", Arg::quoted_hole("<response の形に従う JSON>")),
        )
    }

    /// 判定の response を渡す呼び出し。
    pub(crate) fn judge(&self, path: &str) -> String {
        self.call(
            Call::new("judge")
                .paths([Arg::literal(path)])
                .schemas(self.schemas())
                .flag("judgments", Arg::quoted_hole("<response の形に従う JSON>")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(surface: Surface) -> NextCommands {
        NextCommands {
            schema_directories: vec!["schemas".to_owned(), "more".to_owned()],
            surface,
        }
    }

    #[test]
    fn コマンド行の入口では_判定の返し方は_judge_のコマンド行() {
        assert_eq!(
            next(Surface::Cli).judge("schedule.json"),
            "semantic-agent-schema judge schedule.json --schemas schemas --schemas more --judgments '<response の形に従う JSON>'"
        );
    }

    #[test]
    fn mcp_の入口では_判定の返し方は_judge_のツール名と_path_を持つ引数() {
        assert_eq!(
            next(Surface::Mcp).judge("schedule.json"),
            r#"呼ぶツール: judge ／ 引数: {"path":"schedule.json","schemas":["schemas","more"],"judgments": <response の形に従う JSON>}"#
        );
    }

    #[test]
    fn コマンド行の入口では_作成の返し方は従来のコマンド行() {
        assert_eq!(
            next(Surface::Cli).create("a.json"),
            "semantic-agent-schema create a.json --schemas schemas --schemas more --json '<response の形に従う JSON ドキュメント>' --reason '<作成の理由>'"
        );
    }

    #[test]
    fn mcp_の入口では_作成の返し方は_path_を持つ引数() {
        assert_eq!(
            next(Surface::Mcp).create("a.json"),
            r#"呼ぶツール: create ／ 引数: {"path":"a.json","schemas":["schemas","more"],"json": <response の形に従う JSON ドキュメント>,"reason": <作成の理由>}"#
        );
    }

    #[test]
    fn mcp_の入口では_直す依頼は_patch_を持たない_update() {
        assert_eq!(
            next(Surface::Mcp).semantic_update("a.json"),
            r#"呼ぶツール: update ／ 引数: {"path":"a.json","schemas":["schemas","more"]}"#
        );
    }

    #[test]
    fn コマンド行の入口では_判定の依頼は_semantic_validate() {
        assert_eq!(
            next(Surface::Cli).semantic_validate("a.json"),
            "semantic-agent-schema semantic validate a.json --schemas schemas --schemas more"
        );
    }

    #[test]
    fn mcp_の入口では_判定の依頼は_semantic_が真の_validate() {
        assert_eq!(
            next(Surface::Mcp).semantic_validate("a.json"),
            r#"呼ぶツール: validate ／ 引数: {"paths":["a.json"],"schemas":["schemas","more"],"semantic":true}"#
        );
    }

    #[test]
    fn mcp_の入口では_検索の返し方は_matches_を持つ_search() {
        let paths = [Path::new("a.json").unwrap(), Path::new("b.json").unwrap()];
        assert_eq!(
            next(Surface::Mcp).search_matches(&paths),
            r#"呼ぶツール: search ／ 引数: {"paths":["a.json","b.json"],"matches": <response の形に従う JSON>}"#
        );
    }
}
