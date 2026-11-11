//! 拒否したときに返す「次にすること」。実行したコマンドと失敗の code から組む。
//! 入口（Surface）に応じて、コマンド行かツールの呼び出しにする。
//! 引数の値は、AI が作り直すものを `<…>` の書き方に置き換える。

use semantic_agent_schema_application::{Arg, Call, Surface};
use semantic_agent_schema_domain::{ErrorCode, Failure, Path};

use super::cli::Command;

const PATH_PLACEHOLDER: &str = "<working tree の中の path>";
const SCHEMAS_PLACEHOLDER: &str = "<$id の Concrete を持つディレクトリ>";

fn args(paths: &[Path]) -> Vec<Arg> {
    paths
        .iter()
        .map(|path| Arg::literal(path.as_str()))
        .collect()
}

fn one(path: &Path) -> Vec<Arg> {
    vec![Arg::literal(path.as_str())]
}

fn quoted(text: &str) -> Arg {
    Arg::quoted_hole(text)
}

impl Command {
    /// 拒否した失敗に対する、次にすること。
    pub fn next(&self, surface: Surface, failure: &Failure) -> String {
        self.next_call(failure).render(surface)
    }

    fn next_call(&self, failure: &Failure) -> Call {
        let code = failure.code();
        match (self, code) {
            (_, ErrorCode::PathOutside) => self.line(Some(PATH_PLACEHOLDER), None),
            (
                Self::Review {
                    paths,
                    schemas,
                    design_system,
                    ..
                },
                ErrorCode::OutOverlap,
            ) => Call::new("review")
                .paths(args(paths))
                .schemas(args(schemas))
                .flag("design-system", Arg::literal(design_system.as_str()))
                .flag("out", Arg::hole("<入力と重ならないディレクトリ>")),
            (
                Self::Render {
                    paths,
                    schemas,
                    design_system,
                    ..
                },
                ErrorCode::OutOverlap,
            ) => Call::new("render")
                .paths(args(paths))
                .schemas(args(schemas))
                .flag("design-system", Arg::literal(design_system.as_str()))
                .flag("out", Arg::hole("<入力と重ならないディレクトリ>")),
            (Self::Create { path, schemas, .. }, ErrorCode::FileExists) => Call::new("update")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("patch", quoted("<JSON Patch>")),
            (Self::Create { path, schemas, .. }, ErrorCode::InvalidJson) => Call::new("create")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("json", quoted("<直した JSON ドキュメント>"))
                .flag("reason", quoted("<作成の理由>")),
            (
                Self::Create { path, schemas, .. },
                ErrorCode::SchemaViolation | ErrorCode::ConventionViolation,
            ) => Call::new("create")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("json", quoted("<違反を直した JSON ドキュメント>"))
                .flag("reason", quoted("<作成の理由>")),
            (
                Self::Describe {
                    path, schema_id, ..
                },
                ErrorCode::SchemaNotFound,
            ) => Call::new("describe")
                .paths(one(path))
                .schemas([Arg::hole(SCHEMAS_PLACEHOLDER)])
                .flag("schema", Arg::literal(schema_id)),
            (Self::Improve { schema_id, .. }, ErrorCode::SchemaNotFound) => Call::new("improve")
                .schemas([Arg::hole(SCHEMAS_PLACEHOLDER)])
                .flag("schema", Arg::literal(schema_id)),
            (_, ErrorCode::SchemaNotFound) => self.line(None, Some(SCHEMAS_PLACEHOLDER)),
            (Self::Update { path, schemas, .. }, ErrorCode::SchemaViolation) => Call::new("update")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("patch", quoted("<違反を直した JSON Patch>")),
            (
                Self::Update { path, schemas, .. },
                ErrorCode::PatchNotApplicable | ErrorCode::HashMismatch,
            ) => Call::new("update")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("patch", quoted("<直した JSON Patch>")),
            (Self::Update { path, schemas, .. }, ErrorCode::InvalidJson)
                if failure.path() != path.as_str() =>
            {
                Call::new("update")
                    .paths(one(path))
                    .schemas(args(schemas))
                    .flag("patch", quoted("<直した JSON Patch>"))
            }
            (Self::Judge { path, schemas, .. }, ErrorCode::SchemaViolation) => Call::new("judge")
                .paths(one(path))
                .schemas(args(schemas))
                .flag("judgments", quoted("<違反を直した judgments>")),
            (Self::Judge { path, schemas, .. }, ErrorCode::InvalidJson)
                if failure.path().is_empty() =>
            {
                Call::new("judge")
                    .paths(one(path))
                    .schemas(args(schemas))
                    .flag("judgments", quoted("<直した judgments>"))
            }
            (
                Self::Judge { path, schemas, .. },
                ErrorCode::HashMismatch | ErrorCode::ResponseMismatch,
            ) => Call::new("validate")
                .paths(one(path))
                .schemas(args(schemas)),
            (Self::History { .. }, ErrorCode::OperationNotFound) => Call::new("history"),
            (
                Self::Update { path, schemas, .. } | Self::Judge { path, schemas, .. },
                ErrorCode::FileNotFound,
            ) => missing(path, schemas),
            (Self::Validate { paths, schemas }, ErrorCode::FileNotFound) => paths
                .first()
                .map_or_else(|| self.line(None, None), |path| missing(path, schemas)),
            _ => self.line(None, None),
        }
    }

    /// 同じコマンドの呼び出し。AI が作り直す値は `<…>` にする。`path` ・ `schemas` は置き換える値。
    fn line(&self, path: Option<&str>, schemas: Option<&str>) -> Call {
        let schema_args = |schemas_in: &[Path]| match schemas {
            Some(replacement) => vec![Arg::hole(replacement)],
            None => args(schemas_in),
        };
        let path_args = |paths_in: &[Path]| match path {
            Some(replacement) => vec![Arg::hole(replacement)],
            None => args(paths_in),
        };
        match self {
            Self::Create {
                path: p, schemas, ..
            } => Call::new("create")
                .paths(path_args(std::slice::from_ref(p)))
                .schemas(schema_args(schemas))
                .flag("json", quoted("<JSON ドキュメント>"))
                .flag("reason", quoted("<作成の理由>")),
            Self::Update {
                path: p, schemas, ..
            } => Call::new("update")
                .paths(path_args(std::slice::from_ref(p)))
                .schemas(schema_args(schemas))
                .flag("patch", quoted("<JSON Patch>")),
            Self::Validate { paths: ps, schemas } => Call::new("validate")
                .paths(path_args(ps))
                .schemas(schema_args(schemas)),
            Self::Describe {
                path: p,
                schemas,
                schema_id,
            } => Call::new("describe")
                .paths(path_args(std::slice::from_ref(p)))
                .schemas(schema_args(schemas))
                .flag("schema", Arg::literal(schema_id)),
            Self::Improve { schemas, schema_id } => Call::new("improve")
                .schemas(schema_args(schemas))
                .flag("schema", Arg::literal(schema_id)),
            Self::Judge {
                path: p, schemas, ..
            } => Call::new("judge")
                .paths(path_args(std::slice::from_ref(p)))
                .schemas(schema_args(schemas))
                .flag("judgments", quoted("<response の形に従う JSON>")),
            Self::Render {
                paths: ps,
                schemas,
                design_system,
                out,
            } => Call::new("render")
                .paths(path_args(ps))
                .schemas(schema_args(schemas))
                .flag("design-system", Arg::literal(design_system.as_str()))
                .flag("out", Arg::literal(out.as_str())),
            Self::Review {
                paths: ps,
                schemas,
                design_system,
                out,
            } => Call::new("review")
                .paths(path_args(ps))
                .schemas(schema_args(schemas))
                .flag("design-system", Arg::literal(design_system.as_str()))
                .flag("out", Arg::literal(out.as_str())),
            Self::History {
                paths: ps,
                locations,
                limit,
                operation,
            } => {
                let mut call = Call::new("history").paths(path_args(ps));
                for location in locations {
                    call = call.flag("location", Arg::literal(location.as_str()));
                }
                if let Some(limit) = limit {
                    call = call.flag("limit", Arg::json(limit.to_string()));
                }
                if let Some(operation) = operation {
                    call = call.flag("operation", Arg::literal(operation));
                }
                call
            }
        }
    }
}

/// 文書が無いときの次にすること。生成の依頼を受け取る。
fn missing(path: &Path, schemas: &[Path]) -> Call {
    Call::new("describe")
        .paths(one(path))
        .schemas(args(schemas))
        .flag("schema", Arg::hole("<Concrete の $id>"))
}
