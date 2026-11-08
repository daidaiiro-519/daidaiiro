//! `<script>` の JS を読む（oxc_parser）。構文の誤りを見つけ、`JSON.parse(document.getElementById("id").textContent)` で
//! 読んだデータから始まるメンバーの参照（`for…of` の要素を含む）を集める。
//!
//! 追える形は、変数の初期値 ・ `for…of` ・ 名前か添字のリテラルで引くメンバーだけである。
//! 変数を作り直す ・ 計算した名前で引く ・ 関数に渡す、などは追わない。型の検査や lint はしない。

use std::collections::HashMap;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, BindingPattern, CallExpression, Expression, ForOfStatement, ForStatementLeft,
    MemberExpression, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType};
use semantic_agent_schema_application::{Root, Step};

/// JS が読んだ欄 1 つ。`offset` は、JS のソースの中の位置（バイト）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub root: Root,
    pub steps: Vec<Step>,
    pub offset: usize,
}

/// 構文の誤り。`offset` は、JS のソースの中の位置（バイト）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SyntaxError {
    pub message: String,
    pub offset: usize,
}

/// データを入れた `<script type="application/json" id="…">` の id から、それが持つ欄へ。
pub(super) type DataBlocks = HashMap<String, (Root, Vec<Step>)>;

/// JS を読む。`module` なら ES モジュール、そうでなければ classic script として読む。
pub(super) fn analyze(
    source: &str,
    module: bool,
    data: &DataBlocks,
) -> Result<Vec<Found>, SyntaxError> {
    let allocator = Allocator::default();
    let source_type = if module {
        SourceType::mjs()
    } else {
        SourceType::script()
    };
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(error) = parsed.diagnostics.first() {
        let offset = error.labels.first().map_or(0, |label| label.offset());
        return Err(SyntaxError {
            message: error.message.to_string(),
            offset: usize::try_from(offset).unwrap_or(0),
        });
    }
    let mut visitor = References {
        data,
        bindings: HashMap::new(),
        found: Vec::new(),
    };
    visitor.visit_program(&parsed.program);
    Ok(visitor.found)
}

#[derive(Clone)]
struct Bound {
    root: Root,
    steps: Vec<Step>,
}

struct References<'d> {
    data: &'d DataBlocks,
    bindings: HashMap<String, Bound>,
    found: Vec<Found>,
}

impl References<'_> {
    /// 式が指す欄。追えない式なら `None`。
    fn resolve(&self, expression: &Expression<'_>) -> Option<Bound> {
        match expression.without_parentheses() {
            Expression::Identifier(identifier) => {
                self.bindings.get(identifier.name.as_str()).cloned()
            }
            Expression::CallExpression(call) => self.data_of(call),
            other => {
                let member = other.as_member_expression()?;
                self.resolve_member(member)
            }
        }
    }

    fn resolve_member(&self, member: &MemberExpression<'_>) -> Option<Bound> {
        let mut bound = self.resolve(member.object())?;
        match member {
            MemberExpression::StaticMemberExpression(access) => {
                bound
                    .steps
                    .push(Step::Field(access.property.name.to_string()));
            }
            MemberExpression::ComputedMemberExpression(access) => {
                match access.expression.without_parentheses() {
                    Expression::NumericLiteral(_) => bound.steps.push(Step::Element),
                    Expression::StringLiteral(text) => {
                        bound
                            .steps
                            .push(Step::Field(text.value.display().to_string()));
                    }
                    _ => return None,
                }
            }
            MemberExpression::PrivateFieldExpression(_) => return None,
        }
        Some(bound)
    }

    /// `JSON.parse(document.getElementById("id").textContent)` の、データを入れた所が持つ欄。
    fn data_of(&self, call: &CallExpression<'_>) -> Option<Bound> {
        if !call.callee.is_specific_member_access("JSON", "parse") {
            return None;
        }
        let Some(Argument::StaticMemberExpression(text)) = call.arguments.first() else {
            return None;
        };
        if text.property.name != "textContent" {
            return None;
        }
        let Expression::CallExpression(lookup) = text.object.without_parentheses() else {
            return None;
        };
        if !lookup
            .callee
            .is_specific_member_access("document", "getElementById")
        {
            return None;
        }
        let Some(Argument::StringLiteral(id)) = lookup.arguments.first() else {
            return None;
        };
        self.data
            .get(id.value.as_str()?)
            .map(|(root, steps)| Bound {
                root: *root,
                steps: steps.clone(),
            })
    }

    fn record(&mut self, bound: Bound, offset: usize) {
        self.found.push(Found {
            root: bound.root,
            steps: bound.steps,
            offset,
        });
    }
}

impl<'a> Visit<'a> for References<'_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(name), Some(init)) =
            (&declarator.id, &declarator.init)
            && let Some(bound) = self.resolve(init)
        {
            self.bindings.insert(name.name.to_string(), bound);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = &statement.left
            && let [declarator] = declaration.declarations.as_slice()
            && let BindingPattern::BindingIdentifier(name) = &declarator.id
            && let Some(mut bound) = self.resolve(&statement.right)
        {
            bound.steps.push(Step::Element);
            self.bindings.insert(name.name.to_string(), bound);
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        // メソッドの呼び出し（`list.map(…)` など）の名前は、欄ではない。持ち主の欄だけを読む
        match call.callee.without_parentheses().as_member_expression() {
            Some(method) => self.visit_expression(method.object()),
            None => self.visit_expression(&call.callee),
        }
        call.arguments
            .iter()
            .for_each(|argument| self.visit_argument(argument));
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        if let Some(bound) = self.resolve_member(member) {
            self.record(bound, member.span().start as usize);
        }
        walk::walk_member_expression(self, member);
    }
}
