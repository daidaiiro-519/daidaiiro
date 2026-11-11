//! 補完のユースケース「描画（render）」。トランザクションスクリプト：集約や値オブジェクトを作らず、
//! ポートを順に呼ぶ関数の並びで、最後まで書く。判定 ・ 検証の中核のモジュールは使わない。
//!
//! 流れは、デザインシステムを読んで契約のスキーマで検証する → テンプレートとデザイントークンを読んで検査する →
//! インスタンスごとに Concrete で検証し、テンプレートが読む欄を静的に照らして描く → 書き出す先を確かめる →
//! 全部がそろってから書き出す、である。どこかで拒否したときは、1 つも書き出さない。
//!
//! 事前：対象の文書が作成済みで、契約に従うデザインシステムが渡されている。
//! 事後（成功）：出力先に HTML が書かれる。文字と地の比が、明暗の両方で基準を満たす。
//! 事後（失敗）：何も書かれない。

mod catalog;
mod contrast;
mod frame;
mod template;
mod tokens;

use semantic_agent_schema_domain::{
    Document, ErrorCode, Failure, Path, Pointer, SchemaDefinition, Violation, ids,
};
use serde_json::{Value, json};

use crate::events::prompt::not_found;
use crate::ports::{Documents, PageTemplates, Schemas, Validator};

pub(crate) use frame::frame_style;
pub use template::{Injection, Reference, Root, Step, TemplateAnalysis, TemplateSource};

/// 描画の引数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderInput {
    /// 描くインスタンスの path。
    pub paths: Vec<Path>,
    /// デザインシステムの path。
    pub design_system: Path,
    /// HTML を書き出すディレクトリ。
    pub out: Path,
}

/// 書き出した HTML 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// 描いたインスタンスの path。
    pub path: Path,
    /// 書き出した HTML の path。
    pub out: Path,
}

impl Rendered {
    pub(crate) fn to_json(&self) -> Value {
        json!({"event": "rendered", "path": self.path.as_str(), "out": self.out.as_str()})
    }
}

/// 読んで検査したデザイントークン。
pub(crate) struct CheckedTokens {
    path: Path,
    tree: Value,
    list: Vec<tokens::Token>,
    order: Vec<String>,
    results: Vec<contrast::PairResult>,
}

/// 読んで検査したデザインシステム。
pub(crate) struct DesignSystem {
    templates: Vec<(String, TemplateSource)>,
    tokens: CheckedTokens,
}

/// 描き終えた HTML 1 つ。
pub(crate) struct Page {
    pub(crate) path: Path,
    pub(crate) out: Path,
    pub(crate) html: String,
}

/// 範囲のインスタンスを、デザインシステムで HTML にして書き出す。
/// 失敗は、見つけたものをすべて返す（1 つも書き出さない）。
pub fn render<D: Documents, V: Validator, S: Schemas, T: PageTemplates>(
    documents: &mut D,
    validator: &V,
    schemas: &S,
    templates: &T,
    input: &RenderInput,
) -> Result<Vec<Rendered>, Vec<Failure>> {
    let design_system = load_design_system(documents, validator, &input.design_system)?;
    let (pages, failures): (Vec<_>, Vec<_>) = input
        .paths
        .iter()
        .map(|path| {
            page(
                &*documents,
                validator,
                schemas,
                templates,
                &design_system,
                path,
                &input.out,
            )
        })
        .partition(Result::is_ok);
    if !failures.is_empty() {
        return Err(failures
            .into_iter()
            .filter_map(Result::err)
            .flatten()
            .collect());
    }
    let pages: Vec<Page> = pages.into_iter().filter_map(Result::ok).collect();
    check_overlap(input, &design_system, &pages).map_err(|failure| vec![failure])?;
    write_all(documents, &pages).map_err(|failure| vec![failure])?;
    Ok(pages
        .into_iter()
        .map(|page| Rendered {
            path: page.path,
            out: page.out,
        })
        .collect())
}

fn invalid_json(path: &Path, error: &serde_json::Error) -> Failure {
    Failure::new(
        ErrorCode::InvalidJson,
        path.as_str(),
        format!("{path} が JSON として読めない（{error}）"),
        "JSON の文法を直して、同じコマンドをもう一度実行する",
    )
}

/// 文書を読んで JSON の値にする。
pub(crate) fn read_json<D: Documents>(
    documents: &D,
    path: &Path,
) -> Result<(Document, Value), Failure> {
    let content = documents.read(path)?.ok_or_else(|| not_found(path))?;
    let value = serde_json::from_slice(&content).map_err(|error| invalid_json(path, &error))?;
    Ok((Document::new(path.clone(), content), value))
}

pub(crate) fn violations_to_failures(path: &Path, violations: &[Violation]) -> Vec<Failure> {
    violations
        .iter()
        .map(|violation| Failure::schema_violation(path.as_str(), violation))
        .collect()
}

/// `base`（ファイルの path）のあるディレクトリからの相対 path を、working tree からの path にする。
/// `..` は、working tree の中に収まるときだけ使える。
fn resolve_relative(base: &Path, relative: &str) -> Result<Path, Failure> {
    let outside = || {
        Failure::new(
            ErrorCode::PathOutside,
            relative,
            format!("{base} からの相対 {relative} は working tree の外を指す"),
            "",
        )
    };
    let mut parts: Vec<&str> = base.as_str().split('/').collect();
    parts.pop();
    for element in relative.split('/') {
        match element {
            ".." => {
                parts.pop().ok_or_else(outside)?;
            }
            "." => {}
            other => parts.push(other),
        }
    }
    Path::new(&parts.join("/")).map_err(|_| outside())
}

fn read_text<D: Documents>(documents: &D, path: &Path) -> Result<String, Failure> {
    let content = documents.read(path)?.ok_or_else(|| not_found(path))?;
    String::from_utf8(content).map_err(|_| {
        Failure::new(
            ErrorCode::FileUnreadable,
            path.as_str(),
            format!("{path} が UTF-8 の文字列として読めない"),
            "path が UTF-8 のテキストのファイルを指していることを確かめて、同じコマンドをもう一度実行する",
        )
    })
}

/// デザインシステムを読み、契約のスキーマで検証して、テンプレートとデザイントークンを読んで検査する。
pub(crate) fn load_design_system<D: Documents, V: Validator>(
    documents: &D,
    validator: &V,
    path: &Path,
) -> Result<DesignSystem, Vec<Failure>> {
    let (document, object) = read_json(documents, path).map_err(|f| vec![f])?;
    let violations = validator
        .check(ids::DESIGN_SYSTEM, &document)
        .map_err(|f| vec![f])?;
    if !violations.is_empty() {
        return Err(violations_to_failures(path, &violations));
    }
    let (loaded, failures): (Vec<_>, Vec<_>) = object["templates"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(view, relative)| {
            let file = resolve_relative(path, relative.as_str().unwrap_or_default())?;
            let text = read_text(documents, &file)?;
            Ok((view.clone(), TemplateSource { path: file, text }))
        })
        .partition(Result::is_ok);
    let tokens = checked_tokens(documents, validator, path, &object);
    let templates: Vec<(String, TemplateSource)> =
        loaded.into_iter().filter_map(Result::ok).collect();
    let mut all: Vec<Failure> = failures.into_iter().filter_map(Result::err).collect();
    let tokens = match tokens {
        Ok(tokens) => Some(tokens),
        Err(more) => {
            all.extend(more);
            None
        }
    };
    match (all.is_empty(), tokens) {
        (true, Some(tokens)) => Ok(DesignSystem { templates, tokens }),
        _ => Err(all),
    }
}

/// デザインシステム（`object`。ファイルは `path`）の tokens のファイルを読んで検証し、
/// 明暗の名前のそろいと、contrast の組の比を確かめる。
fn checked_tokens<D: Documents, V: Validator>(
    documents: &D,
    validator: &V,
    path: &Path,
    object: &Value,
) -> Result<CheckedTokens, Vec<Failure>> {
    let relative = object["tokens"].as_str().unwrap_or_default();
    let tokens_path = resolve_relative(path, relative).map_err(|f| vec![f])?;
    let (document, value) = read_json(documents, &tokens_path).map_err(|f| vec![f])?;
    let resolved = read_tokens(validator, &tokens_path, value)?;
    contrast::check_light_dark(&resolved.tree, tokens_path.as_str()).map_err(|f| vec![f])?;
    let pairs = contrast::pairs_of(object);
    let (results, failures) = contrast::check_contrast(&resolved.tree, &pairs, path.as_str());
    if !failures.is_empty() {
        return Err(failures);
    }
    let text = String::from_utf8_lossy(document.content());
    Ok(CheckedTokens {
        path: tokens_path,
        tree: resolved.tree,
        list: resolved.list,
        order: tokens::token_order(&text),
        results,
    })
}

/// デザイントークンの値を、design-tokens のスキーマで検証し、別名を解く。
/// ファイルに `$schema` が無ければ、検証の前に補う（デザインシステムの tokens の欄が、どの契約かを決めるため）。
/// グループから型を受け継いだトークンは、そのトークンだけを持つ最小のファイルにして同じスキーマで検証する。
fn read_tokens<V: Validator>(
    validator: &V,
    path: &Path,
    mut value: Value,
) -> Result<tokens::Resolved, Vec<Failure>> {
    if let Some(object) = value.as_object_mut() {
        object
            .entry("$schema")
            .or_insert_with(|| json!(ids::DESIGN_TOKENS));
    }
    let bytes = serde_json::to_vec(&value).map_err(|error| vec![invalid_json(path, &error)])?;
    let violations = validator
        .check(ids::DESIGN_TOKENS, &Document::new(path.clone(), bytes))
        .map_err(|f| vec![f])?;
    if !violations.is_empty() {
        return Err(violations_to_failures(path, &violations));
    }
    let resolved = tokens::resolve_tokens(&value, path.as_str())?;
    let inherited: Vec<&tokens::Token> = resolved
        .list
        .iter()
        .filter(|token| token.inherited && !token.alias)
        .collect();
    let mut failures = Vec::new();
    for token in inherited {
        let minimal = json!({
            "$schema": ids::DESIGN_TOKENS,
            "token": {"$type": token.kind, "$value": token.value},
        });
        let bytes =
            serde_json::to_vec(&minimal).map_err(|error| vec![invalid_json(path, &error)])?;
        let checked = validator
            .check(
                ids::DESIGN_TOKENS,
                &Document::new(Path::new("token.json").map_err(|f| vec![f])?, bytes),
            )
            .map_err(|f| vec![f])?;
        failures.extend(checked.iter().map(|violation| {
            // 最小のファイルの中の位置を、デザイントークンのファイルの中の位置に直す
            let inner = violation.instance_location().as_str();
            let rest = inner.strip_prefix("/token").unwrap_or(inner);
            let location = Pointer::new(&format!("{}{rest}", token.location))
                .unwrap_or_else(|_| token.location.clone());
            Failure::new(
                ErrorCode::SchemaViolation,
                path.as_str(),
                format!(
                    "{path} の {location} が {} に違反している：{}",
                    violation.keyword_location(),
                    violation.message()
                ),
                &format!(
                    "{path} の \"{location}\" を {} に合うように直す",
                    violation.keyword_location()
                ),
            )
            .with_instance_location(location)
            .with_keyword_location(violation.keyword_location().to_owned())
        }));
    }
    if failures.is_empty() {
        Ok(resolved)
    } else {
        Err(failures)
    }
}

/// 読んで、Concrete で検証したインスタンス。
pub(crate) struct Instance {
    pub(crate) document: Document,
    pub(crate) value: Value,
    /// 従う Concrete の `$id`（`$schema`）。
    pub(crate) schema_id: String,
    /// 従う Concrete のルートのスキーマ。
    concrete: Value,
}

/// インスタンスを読み、Concrete で検証して、描く。
fn page<D: Documents, V: Validator, S: Schemas, T: PageTemplates>(
    documents: &D,
    validator: &V,
    schemas: &S,
    templates: &T,
    design_system: &DesignSystem,
    path: &Path,
    out: &Path,
) -> Result<Page, Vec<Failure>> {
    let instance = read_instance(documents, validator, schemas, path)?;
    let html = render_instance(
        documents,
        validator,
        schemas,
        templates,
        design_system,
        &instance,
        &json!([]),
    )?;
    let target = output_path(out, path).map_err(|f| vec![f])?;
    Ok(Page {
        path: path.clone(),
        out: target,
        html,
    })
}

/// インスタンスを読み、従う Concrete で検証する。
pub(crate) fn read_instance<D: Documents, V: Validator, S: Schemas>(
    documents: &D,
    validator: &V,
    schemas: &S,
    path: &Path,
) -> Result<Instance, Vec<Failure>> {
    let single = |failure: Failure| vec![failure];
    let (document, value) = read_json(documents, path).map_err(single)?;
    let schema_id = value["$schema"]
        .as_str()
        .ok_or_else(|| {
            single(
                Failure::new(
                    ErrorCode::SchemaNotFound,
                    path.as_str(),
                    format!("{path} の $schema に従う Concrete の $id が無い"),
                    "",
                )
                .with_instance_location(Pointer::from_tokens(["$schema"])),
            )
        })?
        .to_owned();
    let concrete = parse_definition(&schemas.definition(&schema_id).map_err(single)?);
    let violations = validator.check(&schema_id, &document).map_err(single)?;
    if !violations.is_empty() {
        return Err(violations_to_failures(path, &violations));
    }
    Ok(Instance {
        document,
        value,
        schema_id,
        concrete,
    })
}

/// 読んだインスタンスを、テンプレートで描く。`changes` は、変わった位置の一覧（各要素は `{location, op}`）で、
/// テンプレートが `changes` として引ける。描画だけのときは空の配列。
pub(crate) fn render_instance<D: Documents, V: Validator, S: Schemas, T: PageTemplates>(
    documents: &D,
    validator: &V,
    schemas: &S,
    templates: &T,
    design_system: &DesignSystem,
    instance: &Instance,
    changes: &Value,
) -> Result<String, Vec<Failure>> {
    let single = |failure: Failure| vec![failure];
    let path = instance.document.path();
    if instance.schema_id == ids::DESIGN_SYSTEM
        && template::view_of(&instance.concrete) == Some("design-system")
    {
        return render_catalog(
            documents,
            validator,
            schemas,
            templates,
            path,
            &instance.value,
        );
    }
    let definitions: Vec<Value> = schemas
        .referenced_definitions(&instance.schema_id)
        .map_err(single)?
        .iter()
        .map(parse_definition)
        .collect();
    render_with_template(
        templates,
        design_system,
        path,
        &instance.value,
        &instance.concrete,
        &definitions,
        changes,
    )
}

impl DesignSystem {
    /// 検査したデザイントークン。
    pub(crate) fn tokens(&self) -> &CheckedTokens {
        &self.tokens
    }
}

fn parse_definition(definition: &SchemaDefinition) -> Value {
    serde_json::from_str(definition.content()).unwrap_or(Value::Null)
}

/// x-view で選んだ使う側のテンプレートで描く。描く前に、テンプレートが読む欄を静的に照らす。
fn render_with_template<T: PageTemplates>(
    templates: &T,
    design_system: &DesignSystem,
    path: &Path,
    value: &Value,
    concrete: &Value,
    definitions: &[Value],
    changes: &Value,
) -> Result<String, Vec<Failure>> {
    let missing = |reason: String| {
        vec![Failure::new(
            ErrorCode::TemplateMissing,
            path.as_str(),
            format!("{path}：{reason}"),
            "",
        )]
    };
    let view = template::view_of(concrete).ok_or_else(|| {
        missing(format!(
            "{} のルートスキーマに x-view が無い",
            concrete["$id"].as_str().unwrap_or_default()
        ))
    })?;
    let source = design_system
        .templates
        .iter()
        .find(|(name, _)| name == view)
        .map(|(_, source)| source)
        .ok_or_else(|| {
            missing(format!(
                "x-view {view} のテンプレートがデザインシステムに無い"
            ))
        })?;
    let analysis = templates.analyze(source).map_err(|f| vec![f])?;
    let failures: Vec<Failure> = template::unknown_name_failures(source, &analysis)
        .into_iter()
        .chain(template::injection_failures(source, &analysis))
        .chain(template::check_references(
            source,
            &analysis,
            concrete,
            definitions,
            &design_system.tokens.tree,
        ))
        .collect();
    if !failures.is_empty() {
        return Err(failures);
    }
    templates
        .render(source, value, &design_system.tokens.tree, changes)
        .map_err(|f| vec![f])
}

/// デザインシステムのインスタンスを、基盤が持つカタログのテンプレートで描く。
/// カタログの値は、インスタンスの tokens と contrast から作る（--design-system のものとは限らない）。
fn render_catalog<D: Documents, V: Validator, S: Schemas, T: PageTemplates>(
    documents: &D,
    validator: &V,
    schemas: &S,
    templates: &T,
    path: &Path,
    value: &Value,
) -> Result<String, Vec<Failure>> {
    let tokens = checked_tokens(documents, validator, path, value)?;
    let schema = schemas
        .definition(ids::DESIGN_SYSTEM)
        .map_err(|f| vec![f])?;
    let catalog = catalog::catalog_of(
        value,
        schema.content(),
        &tokens.list,
        &tokens.order,
        &tokens.results,
    );
    templates.render_catalog(&catalog).map_err(|f| vec![f])
}

/// 書き出す path。`--out` の下に、元の path の `.json` を `.html` にしたもの。
pub(crate) fn output_path(out: &Path, path: &Path) -> Result<Path, Failure> {
    let stem = path.as_str().strip_suffix(".json").unwrap_or(path.as_str());
    Path::new(&format!("{out}/{stem}.html"))
}

/// 書き出す先が入力と重なれば `out_overlap`。重なるのは、`--out` か書き出す path が入力のファイル
/// （インスタンス ・ デザインシステム ・ テンプレート ・ デザイントークン）と同じとき、書き出す path どうしが同じときである。
pub(crate) fn check_overlap(
    input: &RenderInput,
    design_system: &DesignSystem,
    pages: &[Page],
) -> Result<(), Failure> {
    let inputs: Vec<&Path> = input
        .paths
        .iter()
        .chain(std::iter::once(&input.design_system))
        .chain(design_system.templates.iter().map(|(_, t)| &t.path))
        .chain(std::iter::once(&design_system.tokens.path))
        .collect();
    let overlap = |message: String| {
        Failure::new(
            ErrorCode::OutOverlap,
            input.out.as_str(),
            message,
            "入力と重ならないディレクトリを --out に指定して、同じコマンドをもう一度実行する",
        )
    };
    if inputs.contains(&&input.out) {
        return Err(overlap(format!(
            "--out {} が入力のファイルと同じ path",
            input.out
        )));
    }
    for (index, page) in pages.iter().enumerate() {
        if inputs.contains(&&page.out) {
            return Err(overlap(format!(
                "書き出す {} は入力のファイルの path",
                page.out
            )));
        }
        if pages[..index].iter().any(|earlier| earlier.out == page.out) {
            return Err(overlap(format!(
                "書き出す {} が、別のインスタンスの書き出しと同じ path",
                page.out
            )));
        }
    }
    Ok(())
}

/// 描き終えた HTML を、すべて書き出す。1 つずつ、一時ファイル → fsync → 名前の変更で書く。
pub(crate) fn write_all<D: Documents>(documents: &mut D, pages: &[Page]) -> Result<(), Failure> {
    for page in pages {
        let written = documents
            .write_temporary(&page.out, page.html.as_bytes())
            .and_then(|()| documents.sync_temporary(&page.out))
            .and_then(|()| documents.rename_temporary(&page.out));
        if let Err(failure) = written {
            documents.remove_temporary(&page.out)?;
            return Err(failure);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Path {
        Path::new(text).unwrap()
    }

    #[test]
    fn 相対_path_は_ファイルのあるディレクトリから解く() {
        let resolved = resolve_relative(&path("design/system.json"), "templates/memo.html");
        assert_eq!(
            resolved.map(|p| p.as_str().to_owned()),
            Ok("design/templates/memo.html".to_owned())
        );
    }

    #[test]
    fn working_tree_に収まる_親への道は使える() {
        let resolved = resolve_relative(&path("design/sub/system.json"), "../shared/a.html");
        assert_eq!(
            resolved.map(|p| p.as_str().to_owned()),
            Ok("design/shared/a.html".to_owned())
        );
    }

    #[test]
    fn working_tree_の外へ出る相対_path_は_path_outside() {
        let resolved = resolve_relative(&path("design/system.json"), "../../memo.html");
        assert_eq!(resolved.map_err(|f| f.code()), Err(ErrorCode::PathOutside));
    }

    #[test]
    fn 書き出す_path_は_out_の下で_json_を_html_にする() {
        let made = output_path(&path("site"), &path("notes/b.json"));
        assert_eq!(
            made.map(|p| p.as_str().to_owned()),
            Ok("site/notes/b.html".to_owned())
        );
    }

    #[test]
    fn json_でない_path_には_html_を足す() {
        let made = output_path(&path("site"), &path("notes/b"));
        assert_eq!(
            made.map(|p| p.as_str().to_owned()),
            Ok("site/notes/b.html".to_owned())
        );
    }
}
