//! 拒否したときに返す「次に実行するコマンド行」。実行したコマンドと失敗の code から組む。
//! 引数の値は、AI が作り直すものを `<…>` の書き方に置き換える。

use semantic_agent_schema_domain::{ErrorCode, Failure, Path};

use super::cli::Command;

const PROGRAM: &str = "semantic-agent-schema";
const PATH_PLACEHOLDER: &str = "<working tree の中の path>";
const SCHEMAS_PLACEHOLDER: &str = "<$id の Concrete を持つディレクトリ>";

fn joined(paths: &[Path]) -> String {
    paths.iter().map(Path::as_str).collect::<Vec<_>>().join(" ")
}

/// `--schemas a --schemas b`。
fn flags(schemas: &[Path]) -> String {
    schemas
        .iter()
        .map(|schema| format!("--schemas {schema}"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Command {
    /// このコマンドが操作の記録を使うか。
    pub fn uses_records(&self) -> bool {
        matches!(
            self,
            Self::Create { .. }
                | Self::Update { .. }
                | Self::Validate { .. }
                | Self::Judge { .. }
                | Self::SemanticValidate { .. }
                | Self::Log { .. }
        )
    }

    /// 拒否した失敗に対する、次に実行するコマンド行。
    pub fn next(&self, failure: &Failure) -> String {
        let code = failure.code();
        match (self, code) {
            (_, ErrorCode::PathOutside) => self.line(Some(PATH_PLACEHOLDER), None),
            (Self::Create { path, schemas, .. }, ErrorCode::FileExists) => {
                format!("{PROGRAM} semantic update {path} {}", flags(schemas))
            }
            (Self::Create { path, schemas, .. }, ErrorCode::InvalidJson) => format!(
                "{PROGRAM} create {path} {} --json '<直した JSON ドキュメント>'",
                flags(schemas)
            ),
            (
                Self::Create { path, schemas, .. },
                ErrorCode::SchemaViolation | ErrorCode::ConventionViolation,
            ) => format!(
                "{PROGRAM} create {path} {} --json '<違反を直した JSON ドキュメント>'",
                flags(schemas)
            ),
            (
                Self::SemanticCreate {
                    path, schema_id, ..
                },
                ErrorCode::SchemaNotFound,
            ) => format!(
                "{PROGRAM} semantic create {path} --schemas {SCHEMAS_PLACEHOLDER} --schema {schema_id}"
            ),
            (_, ErrorCode::SchemaNotFound) => self.line(None, Some(SCHEMAS_PLACEHOLDER)),
            (Self::Update { path, schemas, .. }, ErrorCode::SchemaViolation) => format!(
                "{PROGRAM} update {path} {} --patch '<違反を直した JSON Patch>'",
                flags(schemas)
            ),
            (
                Self::Update { path, schemas, .. } | Self::SemanticUpdate { path, schemas },
                ErrorCode::PatchNotApplicable | ErrorCode::HashMismatch,
            ) => format!("{PROGRAM} semantic update {path} {}", flags(schemas)),
            (Self::Update { path, schemas, .. }, ErrorCode::InvalidJson)
                if failure.path() != path.as_str() =>
            {
                format!(
                    "{PROGRAM} update {path} {} --patch '<直した JSON Patch>'",
                    flags(schemas)
                )
            }
            (Self::Judge { path, schemas, .. }, ErrorCode::SchemaViolation) => format!(
                "{PROGRAM} validate {path} {} --judgments '<違反を直した judgments>'",
                flags(schemas)
            ),
            (Self::Judge { path, schemas, .. }, ErrorCode::InvalidJson)
                if failure.path().is_empty() =>
            {
                format!(
                    "{PROGRAM} validate {path} {} --judgments '<直した judgments>'",
                    flags(schemas)
                )
            }
            (
                Self::Judge { path, schemas, .. },
                ErrorCode::HashMismatch | ErrorCode::ResponseMismatch,
            ) => format!("{PROGRAM} semantic validate {path} {}", flags(schemas)),
            (
                Self::ReceiveMatches { paths, .. },
                ErrorCode::HashMismatch | ErrorCode::ResponseMismatch,
            ) => format!(
                "{PROGRAM} semantic search {} --question <同じ問い>",
                joined(paths)
            ),
            (Self::ReceiveMatches { paths, .. }, ErrorCode::SchemaViolation) => format!(
                "{PROGRAM} search {} --matches '<違反を直した matches>'",
                joined(paths)
            ),
            (Self::Log { .. }, ErrorCode::OperationNotFound) => PROGRAM.to_owned() + " log",
            (
                Self::Update { path, schemas, .. }
                | Self::SemanticUpdate { path, schemas }
                | Self::Judge { path, schemas, .. }
                | Self::SemanticValidate { path, schemas, .. },
                ErrorCode::FileNotFound,
            ) => missing(path, schemas),
            (Self::Validate { paths, schemas }, ErrorCode::FileNotFound) => paths
                .first()
                .map_or_else(|| self.line(None, None), |path| missing(path, schemas)),
            _ => self.line(None, None),
        }
    }

    /// 同じコマンドの行。AI が作り直す値は `<…>` にする。`path` ・ `schemas` は置き換える値。
    fn line(&self, path: Option<&str>, schemas: Option<&str>) -> String {
        let schema_flags = |schemas_in: &[Path]| match schemas {
            Some(replacement) => format!("--schemas {replacement}"),
            None => flags(schemas_in),
        };
        let paths = |paths_in: &[Path]| match path {
            Some(replacement) => replacement.to_owned(),
            None => joined(paths_in),
        };
        match self {
            Self::Create {
                path: p, schemas, ..
            } => format!(
                "{PROGRAM} create {} {} --json '<JSON ドキュメント>'",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas)
            ),
            Self::SemanticCreate {
                path: p,
                schemas,
                schema_id,
            } => format!(
                "{PROGRAM} semantic create {} {} --schema {schema_id}",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas)
            ),
            Self::Update {
                path: p, schemas, ..
            } => format!(
                "{PROGRAM} update {} {} --patch '<JSON Patch>'",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas)
            ),
            Self::SemanticUpdate { path: p, schemas } => format!(
                "{PROGRAM} semantic update {} {}",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas)
            ),
            Self::Validate { paths: ps, schemas } => {
                format!("{PROGRAM} validate {} {}", paths(ps), schema_flags(schemas))
            }
            Self::Judge {
                path: p,
                schemas,
                all,
                ..
            } => format!(
                "{PROGRAM} validate {} {} --judgments '<response の形に従う JSON>'{}",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas),
                if *all { " --all" } else { "" }
            ),
            Self::SemanticValidate {
                path: p,
                schemas,
                all,
            } => format!(
                "{PROGRAM} semantic validate {} {}{}",
                paths(std::slice::from_ref(p)),
                schema_flags(schemas),
                if *all { " --all" } else { "" }
            ),
            Self::Search { paths: ps, .. } => {
                format!("{PROGRAM} search {} --where <同じ条件>", paths(ps))
            }
            Self::ReceiveMatches { paths: ps, .. } => format!(
                "{PROGRAM} search {} --matches '<response の形に従う JSON>'",
                paths(ps)
            ),
            Self::SemanticSearch { paths: ps, .. } => format!(
                "{PROGRAM} semantic search {} --question <同じ問い>",
                paths(ps)
            ),
            Self::Render {
                paths: ps,
                schemas,
                design_system,
                out,
            } => format!(
                "{PROGRAM} render {} {} --design-system {design_system} --out {out}",
                paths(ps),
                schema_flags(schemas)
            ),
            Self::Log {
                paths: ps,
                limit,
                operation,
            } => {
                let mut line = format!("{PROGRAM} log");
                if !ps.is_empty() {
                    line.push(' ');
                    line.push_str(&paths(ps));
                }
                if let Some(limit) = limit {
                    line.push_str(&format!(" --limit {limit}"));
                }
                if let Some(operation) = operation {
                    line.push_str(&format!(" --operation {operation}"));
                }
                line
            }
        }
    }
}

/// 文書が無いときの次にすること。作成の prompt を依頼する。
fn missing(path: &Path, schemas: &[Path]) -> String {
    format!(
        "{PROGRAM} semantic create {path} {} --schema <Concrete の $id>",
        flags(schemas)
    )
}
