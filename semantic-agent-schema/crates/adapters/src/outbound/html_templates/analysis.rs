//! テンプレートの静的な読み取り。minijinja の構文木（`unstable_machinery`）をたどり、次の 4 つを集める。
//!
//! - `value` ・ `tokens` ・ `changes` から始まる欄の参照（`{% for %}` の要素 ・ `{% set %}` ・ `{% with %}` に入れた欄もたどる）
//! - 渡していない名前
//! - `<script>` と `<style>` の中への値の差し込み
//! - `<script>` の JS が読む欄（データは `<script type="application/json" id="…">{{ … | tojson }}</script>` から読む）
//!
//! たどれない形（計算した名前で引く ・ 関数に渡す ・ 変数を作り直す）は、欄として照らさない。

use std::collections::HashMap;

use minijinja::machinery::ast::{Call, CallArg, Expr, Stmt};
use minijinja::machinery::{Span, parse};
use minijinja::value::ValueKind;
use semantic_agent_schema_application::{
    Injection, Reference, Root, Step, TemplateAnalysis, TemplateSource,
};
use semantic_agent_schema_domain::{ErrorCode, Failure};

use super::elements::{self, Element, Kind};
use super::{script, syntax};

/// `<script>` の JS が読む欄に使う、行を探すための印。式 1 つがここに入る。
const MARK: char = '\u{E000}';

/// 名前が指す欄。`None` は、追えない値（`loop` ・ 関数の引数 ・ 計算した値）。
type Bound = Option<Place>;

/// 欄の位置。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    root: Root,
    steps: Vec<Step>,
}

impl Place {
    fn field(mut self, name: &str) -> Self {
        self.steps.push(Step::Field(name.to_owned()));
        self
    }

    fn element(mut self) -> Self {
        self.steps.push(Step::Element);
        self
    }
}

/// 平らにしたテンプレート。文字列は、テンプレートの書かれた文字と、式 1 つを表す印（`MARK`）でできている。
/// `marks` は、文字列の位置とテンプレートの行の対応（位置の順）。
#[derive(Default)]
struct Flat {
    text: String,
    marks: Vec<(usize, u32)>,
    expressions: Vec<FlatExpression>,
}

struct FlatExpression {
    offset: usize,
    line: u32,
    /// インスタンスの値（か、追えない値）から作る式か。tokens だけから作る式は `false`。
    from_value: bool,
    place: Bound,
}

impl Flat {
    fn raw(&mut self, text: &str, line: u32) {
        self.marks.push((self.text.len(), line));
        self.text.push_str(text);
    }

    fn expression(&mut self, line: u32, from_value: bool, place: Bound) {
        self.marks.push((self.text.len(), line));
        self.expressions.push(FlatExpression {
            offset: self.text.len(),
            line,
            from_value,
            place,
        });
        self.text.push(MARK);
    }

    /// 文字列の位置にあたる、テンプレートの行。
    fn line_at(&self, offset: usize) -> u32 {
        let index = self.marks.partition_point(|(start, _)| *start <= offset);
        let Some((start, line)) = index.checked_sub(1).map(|i| self.marks[i]) else {
            return 1;
        };
        let newlines = self.text[start..offset.max(start)].matches('\n').count();
        line + u32::try_from(newlines).unwrap_or(0)
    }
}

struct Walker {
    scope: HashMap<String, Bound>,
    references: Vec<Reference>,
    unknown: Vec<(String, u32)>,
    flat: Flat,
}

fn line_of(span: Span) -> u32 {
    u32::from(span.start_line)
}

fn args<'e, 'a>(args: &'e [CallArg<'a>]) -> Vec<&'e Expr<'a>> {
    args.iter()
        .map(|arg| match arg {
            CallArg::Pos(e)
            | CallArg::Kwarg(_, e)
            | CallArg::PosSplat(e)
            | CallArg::KwargSplat(e) => e,
        })
        .collect()
}

/// 呼び出しの直下の式。関数の名前は含めず、メソッドの呼び出しは持ち主だけを含める。
fn call_children<'e, 'a>(call: &'e Call<'a>) -> Vec<&'e Expr<'a>> {
    let callee: Vec<&Expr> = match &call.expr {
        Expr::Var(_) => Vec::new(),
        Expr::GetAttr(g) => vec![&g.expr],
        other => vec![other],
    };
    callee.into_iter().chain(args(&call.args)).collect()
}

/// 式の直下の式。関数の名前（`range(…)` の `range`）は、名前でなく関数なので含めない。
fn children<'e, 'a>(expr: &'e Expr<'a>) -> Vec<&'e Expr<'a>> {
    match expr {
        Expr::Var(_) | Expr::Const(_) => Vec::new(),
        Expr::Slice(s) => [
            Some(&s.expr),
            s.start.as_ref(),
            s.stop.as_ref(),
            s.step.as_ref(),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Expr::UnaryOp(u) => vec![&u.expr],
        Expr::BinOp(b) => vec![&b.left, &b.right],
        Expr::Compare(c) => std::iter::once(&c.expr)
            .chain(c.ops.iter().map(|op| &op.expr))
            .collect(),
        Expr::IfExpr(i) => [
            Some(&i.test_expr),
            Some(&i.true_expr),
            i.false_expr.as_ref(),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Expr::Filter(f) => f.expr.iter().chain(args(&f.args)).collect(),
        Expr::Test(t) => std::iter::once(&t.expr).chain(args(&t.args)).collect(),
        Expr::GetAttr(g) => vec![&g.expr],
        Expr::GetItem(g) => vec![&g.expr, &g.subscript_expr],
        Expr::Call(c) => call_children(c),
        Expr::List(l) => l.items.iter().collect(),
        Expr::Tuple(t) => t.items.iter().collect(),
        Expr::Map(m) => m.keys.iter().chain(m.values.iter()).collect(),
    }
}

impl Walker {
    fn new() -> Self {
        let mut scope = HashMap::new();
        scope.insert(
            "value".to_owned(),
            Some(Place {
                root: Root::Value,
                steps: Vec::new(),
            }),
        );
        scope.insert(
            "tokens".to_owned(),
            Some(Place {
                root: Root::Tokens,
                steps: Vec::new(),
            }),
        );
        scope.insert(
            "changes".to_owned(),
            Some(Place {
                root: Root::Changes,
                steps: Vec::new(),
            }),
        );
        Self {
            scope,
            references: Vec::new(),
            unknown: Vec::new(),
            flat: Flat::default(),
        }
    }

    /// 式が指す欄。追えない式なら `None`。
    fn resolve(&self, expr: &Expr<'_>) -> Bound {
        match expr {
            Expr::Var(v) => self.scope.get(v.id).cloned().flatten(),
            Expr::GetAttr(g) => self.resolve(&g.expr).map(|place| place.field(g.name)),
            Expr::GetItem(g) => {
                let place = self.resolve(&g.expr)?;
                match &g.subscript_expr {
                    Expr::Const(c) if c.value.kind() == ValueKind::String => {
                        Some(place.field(c.value.as_str().unwrap_or_default()))
                    }
                    Expr::Const(c) if c.value.kind() == ValueKind::Number => Some(place.element()),
                    _ => None,
                }
            }
            // 値をそのまま渡すフィルター
            Expr::Filter(f) if matches!(f.name, "tojson" | "safe") => {
                f.expr.as_ref().and_then(|inner| self.resolve(inner))
            }
            Expr::Filter(f) if matches!(f.name, "first" | "last") => f
                .expr
                .as_ref()
                .and_then(|inner| self.resolve(inner))
                .map(Place::element),
            _ => None,
        }
    }

    /// 式が、インスタンスの値（か、追えない値）から作られるか。tokens だけから作る式は `false`。
    fn depends_on_value(&self, expr: &Expr<'_>) -> bool {
        match expr {
            Expr::Var(v) => !matches!(
                self.scope.get(v.id),
                Some(Some(Place {
                    root: Root::Tokens,
                    ..
                }))
            ),
            other => children(other)
                .into_iter()
                .any(|child| self.depends_on_value(child)),
        }
    }

    fn record(&mut self, place: Place, line: u32) {
        self.references.push(Reference {
            root: place.root,
            steps: place.steps,
            line,
        });
    }

    fn visit_expr(&mut self, expr: &Expr<'_>) {
        match expr {
            Expr::Var(v) => {
                if !self.scope.contains_key(v.id) {
                    self.unknown.push((v.id.to_owned(), line_of(v.span())));
                }
            }
            Expr::GetAttr(_) | Expr::GetItem(_) => match self.resolve(expr) {
                Some(place) => self.record(place, line_of(expr.span())),
                None => children(expr)
                    .into_iter()
                    .for_each(|child| self.visit_expr(child)),
            },
            other => children(other)
                .into_iter()
                .for_each(|child| self.visit_expr(child)),
        }
    }

    /// 名前に値を結ぶ。`target` が名前でなければ（タプルなど）、中の名前を追えない値にする。
    fn bind(&mut self, target: &Expr<'_>, bound: Bound) {
        match target {
            Expr::Var(v) => {
                self.scope.insert(v.id.to_owned(), bound);
            }
            Expr::Tuple(t) => t.items.iter().for_each(|item| self.bind(item, None)),
            Expr::List(l) => l.items.iter().for_each(|item| self.bind(item, None)),
            _ => {}
        }
    }

    fn body(&mut self, stmts: &[Stmt<'_>]) {
        stmts.iter().for_each(|stmt| self.stmt(stmt));
    }

    /// 名前を作る範囲（`for` ・ `with` ・ マクロ）の中を、外の名前を変えずにたどる。
    fn scoped(&mut self, enter: impl FnOnce(&mut Self), run: impl FnOnce(&mut Self)) {
        let outer = self.scope.clone();
        enter(self);
        run(self);
        self.scope = outer;
    }

    fn stmt(&mut self, stmt: &Stmt<'_>) {
        match stmt {
            Stmt::Template(t) => self.body(&t.children),
            Stmt::EmitRaw(r) => self.flat.raw(r.raw, line_of(r.span())),
            Stmt::EmitExpr(e) => {
                self.visit_expr(&e.expr);
                let (from_value, place) = (self.depends_on_value(&e.expr), self.resolve(&e.expr));
                self.flat.expression(line_of(e.span()), from_value, place);
            }
            Stmt::ForLoop(f) => {
                self.visit_expr(&f.iter);
                let element = self.resolve(&f.iter).map(Place::element);
                self.scoped(
                    |walker| {
                        walker.bind(&f.target, element);
                        walker.scope.insert("loop".to_owned(), None);
                    },
                    |walker| {
                        if let Some(filter) = &f.filter_expr {
                            walker.visit_expr(filter);
                        }
                        walker.body(&f.body);
                    },
                );
                self.body(&f.else_body);
            }
            Stmt::IfCond(i) => {
                self.visit_expr(&i.expr);
                self.body(&i.true_body);
                self.body(&i.false_body);
            }
            Stmt::WithBlock(w) => {
                w.assignments
                    .iter()
                    .for_each(|(_, value)| self.visit_expr(value));
                let bounds: Vec<Bound> = w
                    .assignments
                    .iter()
                    .map(|(_, value)| self.resolve(value))
                    .collect();
                self.scoped(
                    |walker| {
                        w.assignments
                            .iter()
                            .zip(bounds)
                            .for_each(|((target, _), bound)| walker.bind(target, bound));
                    },
                    |walker| walker.body(&w.body),
                );
            }
            Stmt::Set(s) => {
                self.visit_expr(&s.expr);
                let bound = self.resolve(&s.expr);
                self.bind(&s.target, bound);
            }
            Stmt::SetBlock(s) => {
                if let Some(filter) = &s.filter {
                    self.visit_expr(filter);
                }
                self.body(&s.body);
                self.bind(&s.target, None);
            }
            Stmt::AutoEscape(a) => {
                self.visit_expr(&a.enabled);
                self.body(&a.body);
            }
            Stmt::FilterBlock(f) => {
                self.visit_expr(&f.filter);
                self.body(&f.body);
            }
            Stmt::Block(b) => self.body(&b.body),
            Stmt::Import(i) => {
                self.visit_expr(&i.expr);
                self.bind(&i.name, None);
            }
            Stmt::FromImport(i) => {
                self.visit_expr(&i.expr);
                i.names
                    .iter()
                    .for_each(|(name, alias)| self.bind(alias.as_ref().unwrap_or(name), None));
            }
            Stmt::Extends(e) => self.visit_expr(&e.name),
            Stmt::Include(i) => self.visit_expr(&i.name),
            Stmt::Macro(m) => {
                m.defaults
                    .iter()
                    .for_each(|default| self.visit_expr(default));
                self.scope.insert(m.name.to_owned(), None);
                self.macro_body(&m.args, &m.body);
            }
            Stmt::CallBlock(c) => {
                call_children(&c.call)
                    .into_iter()
                    .for_each(|e| self.visit_expr(e));
                self.macro_body(&c.macro_decl.args, &c.macro_decl.body);
            }
            Stmt::Do(d) => call_children(&d.call)
                .into_iter()
                .for_each(|e| self.visit_expr(e)),
        }
    }

    fn macro_body(&mut self, args: &[Expr<'_>], body: &[Stmt<'_>]) {
        self.scoped(
            |walker| {
                args.iter().for_each(|arg| walker.bind(arg, None));
                ["varargs", "kwargs", "caller"]
                    .into_iter()
                    .for_each(|name| {
                        walker.scope.insert(name.to_owned(), None);
                    });
            },
            |walker| walker.body(body),
        );
    }
}

fn invalid(source: &TemplateSource, line: u32, message: &str) -> Failure {
    Failure::new(
        ErrorCode::TemplateInvalid,
        source.path.as_str(),
        format!("{} の {line} 行：{message}", source.path),
        &format!(
            "{} の {line} 行を、minijinja の記法と、デザインシステムの templateLanguage の決まりに直す",
            source.path
        ),
    )
    .with_line(line)
}

/// テンプレートを読んで、欄 ・ 名前 ・ 差し込みを集める。記法の誤りと JS の構文の誤りは `template_invalid`。
pub(super) fn analyze(source: &TemplateSource) -> Result<TemplateAnalysis, Failure> {
    let tree = parse(
        &source.text,
        source.path.as_str(),
        syntax::config().map_err(|e| invalid(source, 1, &e.to_string()))?,
    )
    .map_err(|error| {
        let line = error
            .line()
            .and_then(|l| u32::try_from(l).ok())
            .unwrap_or(1);
        invalid(source, line, &format!("{error:#}"))
    })?;
    let mut walker = Walker::new();
    walker.stmt(&tree);
    let Walker {
        references,
        unknown,
        flat,
        ..
    } = walker;
    let elements = elements::scan(&flat.text);
    let mut analysis = TemplateAnalysis {
        references,
        unknown_names: unknown,
        injections: Vec::new(),
    };
    let data = data_blocks(&elements, &flat);
    for element in &elements {
        let inside: Vec<&FlatExpression> = flat
            .expressions
            .iter()
            .filter(|e| element.body.contains(&e.offset))
            .collect();
        match element.kind {
            // <style> に差し込めるのは tokens だけ
            Kind::Style => analysis.injections.extend(
                inside
                    .iter()
                    .filter(|e| e.from_value)
                    .map(|e| injection("style", e.line)),
            ),
            Kind::Script if element.is_javascript() && !inside.is_empty() => {
                // <script> の中には、何も差し込めない。差し込みのある JS は、読まない
                analysis
                    .injections
                    .extend(inside.iter().map(|e| injection("script", e.line)));
            }
            Kind::Script if element.is_javascript() => {
                let body = &flat.text[element.body.clone()];
                let found = script::analyze(body, element.is_module(), &data).map_err(|error| {
                    let line = flat.line_at(element.body.start + error.offset);
                    invalid(
                        source,
                        line,
                        &format!("<script> の JS の構文の誤り：{}", error.message),
                    )
                })?;
                analysis
                    .references
                    .extend(found.into_iter().map(|f| Reference {
                        root: f.root,
                        steps: f.steps,
                        line: flat.line_at(element.body.start + f.offset),
                    }));
            }
            Kind::Script => {}
        }
    }
    Ok(analysis)
}

fn injection(element: &str, line: u32) -> Injection {
    Injection {
        element: element.to_owned(),
        line,
    }
}

/// データを入れた `<script type="application/json" id="…">` の id と、それが持つ欄。
/// 中身が、空白と、欄を指す式 1 つだけのときに限る。
fn data_blocks(elements: &[Element], flat: &Flat) -> script::DataBlocks {
    elements
        .iter()
        .filter(|e| e.kind == Kind::Script && !e.is_javascript())
        .filter_map(|element| {
            let id = element.attribute("id")?;
            let body = &flat.text[element.body.clone()];
            let only = body.replace(MARK, "");
            let marks: Vec<&FlatExpression> = flat
                .expressions
                .iter()
                .filter(|e| element.body.contains(&e.offset))
                .collect();
            let place = match marks.as_slice() {
                [one] if only.trim().is_empty() => one.place.clone()?,
                _ => return None,
            };
            Some((id, (place.root, place.steps)))
        })
        .collect()
}
