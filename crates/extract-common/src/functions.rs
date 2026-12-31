mod scope;
mod test_code;

use crate::ts::node_text;
use archmonitor_plugin_api::{FunctionFact, SourceFile};
pub(crate) use scope::{owners, paired, Scope};
pub use test_code::{extract_tests, mentions_tests, TestStyle};
use tree_sitter::{Node, Tree};

/// Language-specific tree-sitter kinds used to score functions and methods.
#[derive(Clone, Copy, Debug)]
pub struct FunctionSyntax {
    pub function_kinds: &'static [&'static str],
    /// Kinds that count as functions only outside any other function, such as a
    /// Kotlin lambda that initializes a property.
    pub outermost_kinds: &'static [&'static str],
    pub nest_kinds: &'static [&'static str],
    pub decision_kinds: &'static [&'static str],
    pub branch_kinds: &'static [&'static str],
    pub branch_group_kinds: &'static [&'static str],
    pub catch_kinds: &'static [&'static str],
    pub ternary_kinds: &'static [&'static str],
    pub try_kinds: &'static [&'static str],
    pub boolean_kinds: &'static [&'static str],
}

/// Collect function and method metrics from one parsed file.
pub fn extract_functions(
    file: &SourceFile,
    tree: &Tree,
    syntax: &FunctionSyntax,
) -> Vec<FunctionFact> {
    functions_in(file, tree, syntax, false)
}

pub(crate) fn functions_in(
    file: &SourceFile,
    tree: &Tree,
    syntax: &FunctionSyntax,
    with_tests: bool,
) -> Vec<FunctionFact> {
    let mut functions = Vec::new();
    let scope = Scope::default();
    collect_functions(
        tree.root_node(),
        file,
        syntax,
        &scope,
        &mut functions,
        with_tests,
    );
    functions
}

fn collect_functions(
    node: Node<'_>,
    file: &SourceFile,
    syntax: &FunctionSyntax,
    scope: &Scope,
    out: &mut Vec<FunctionFact>,
    with_tests: bool,
) {
    let is_outermost = !scope.in_function && kind_in(node.kind(), syntax.outermost_kinds);
    let is_function = is_outermost || is_scored_function(node, syntax);
    if is_function {
        let mut function = score_function(node, file, syntax);
        if with_tests {
            function.declaration = test_code::declaration(node, file);
            function.empty_body = function_body(node).is_some_and(empty_block);
        }
        function.scope = scope.path_for(node, &file.contents, ".");
        out.push(function);
    }
    let inner = scope.inside(node, &file.contents, is_function);
    let scope = inner.as_ref().unwrap_or(scope);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_functions(child, file, syntax, scope, out, with_tests);
    }
}

fn is_scored_function(node: Node<'_>, syntax: &FunctionSyntax) -> bool {
    kind_in(node.kind(), syntax.function_kinds) && function_body(node).is_some()
}

/// The body, by field name, or by node kind for the Kotlin grammar, which does
/// not name the field.
fn function_body(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("body").or_else(|| {
        let mut cursor = node.walk();
        let body = node
            .named_children(&mut cursor)
            .find(|child| matches!(child.kind(), "function_body" | "block"));
        body
    })
}

fn score_function(node: Node<'_>, file: &SourceFile, syntax: &FunctionSyntax) -> FunctionFact {
    let mut metrics = FunctionMetrics::new();
    // An outermost lambda is its own body.
    let body = function_body(node).unwrap_or(node);
    // The body of a lambda can be one expression, or another lambda.
    if !is_scored_function(body, syntax) {
        score_child(body, 0, file.contents.as_str(), syntax, &mut metrics);
    }
    FunctionFact {
        name: function_name(node, file.contents.as_str()),
        scope: None,
        file: file.relative_path.clone(),
        line: node.start_position().row as u32 + 1,
        line_count: spanned_lines(node),
        nesting_depth: metrics.nesting_depth,
        cyclomatic_complexity: metrics.cyclomatic,
        declaration: None,
        empty_body: false,
    }
}

fn empty_block(body: Node<'_>) -> bool {
    let block = matches!(
        body.kind(),
        "block" | "statement_block" | "compound_statement" | "function_body"
    );
    if !block || body.has_error() {
        return false;
    }
    let mut cursor = body.walk();
    let mut statements = body.named_children(&mut cursor);
    statements.all(|child| child.is_extra() || child.kind() == "pass_statement")
}

struct FunctionMetrics {
    nesting_depth: u32,
    cyclomatic: u32,
}

impl FunctionMetrics {
    fn new() -> Self {
        Self {
            nesting_depth: 0,
            cyclomatic: 1,
        }
    }
}

fn score_node(
    node: Node<'_>,
    depth: u32,
    source: &str,
    syntax: &FunctionSyntax,
    metrics: &mut FunctionMetrics,
) {
    let mut after_else = false;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if !is_scored_function(child, syntax) {
            // An `else if` is a branch of the `if` around it, not a level inside
            // it. In `else { if … }`, a block stands between the two.
            let start = if after_else && is_if(child) {
                depth.saturating_sub(1)
            } else {
                depth
            };
            score_child(child, start, source, syntax, metrics);
        }
        // A comment may stand between `else` and `if`.
        if !child.is_extra() {
            after_else = child.kind() == "else";
        }
    }
}

fn is_if(node: Node<'_>) -> bool {
    matches!(node.kind(), "if_statement" | "if_expression")
}

fn score_child(
    node: Node<'_>,
    depth: u32,
    source: &str,
    syntax: &FunctionSyntax,
    metrics: &mut FunctionMetrics,
) {
    let next_depth = nested_depth(node, depth, syntax, metrics);
    add_decision(node, source, syntax, metrics);
    score_node(node, next_depth, source, syntax, metrics);
}

fn nested_depth(
    node: Node<'_>,
    depth: u32,
    syntax: &FunctionSyntax,
    metrics: &mut FunctionMetrics,
) -> u32 {
    if !kind_in(node.kind(), syntax.nest_kinds) {
        return depth;
    }
    let next = depth + 1;
    if next > metrics.nesting_depth {
        metrics.nesting_depth = next;
    }
    next
}

fn add_decision(
    node: Node<'_>,
    source: &str,
    syntax: &FunctionSyntax,
    metrics: &mut FunctionMetrics,
) {
    if kind_in(node.kind(), syntax.decision_kinds)
        || kind_in(node.kind(), syntax.catch_kinds)
        || kind_in(node.kind(), syntax.ternary_kinds)
        || kind_in(node.kind(), syntax.try_kinds)
    {
        metrics.cyclomatic += 1;
    }
    if kind_in(node.kind(), syntax.branch_group_kinds) {
        metrics.cyclomatic += extra_branches(node, syntax);
    }
    metrics.cyclomatic += boolean_operators(node, source, syntax);
}

fn extra_branches(node: Node<'_>, syntax: &FunctionSyntax) -> u32 {
    let mut count = 0;
    count_branches(node, syntax, &mut count);
    count.saturating_sub(1)
}

fn count_branches(node: Node<'_>, syntax: &FunctionSyntax, count: &mut u32) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if kind_in(child.kind(), syntax.branch_kinds) {
            *count += 1;
        } else if !kind_in(child.kind(), syntax.branch_group_kinds) {
            // A `match` in the selector counts its own branches.
            count_branches(child, syntax, count);
        }
    }
}

/// The operators with which the node itself joins conditions. A Rust `let` chain
/// has several. Its operands may hold strings that say "or", and operators of
/// their own that are counted there.
fn boolean_operators(node: Node<'_>, source: &str, syntax: &FunctionSyntax) -> u32 {
    if !kind_in(node.kind(), syntax.boolean_kinds) {
        return 0;
    }
    let mut cursor = node.walk();
    let operators = node
        .children(&mut cursor)
        .filter(|child| !child.is_named())
        .filter(|child| matches!(node_text(*child, source), "&&" | "||" | "and" | "or"));
    operators.count() as u32
}

fn function_name(node: Node<'_>, source: &str) -> String {
    if let Some(name) = node.child_by_field_name("name") {
        return node_text(name, source).to_string();
    }
    // The declarator of a C++ lambda holds nothing but its parameters.
    let declarator = node
        .child_by_field_name("declarator")
        .filter(|_| node.kind() != "lambda_expression");
    if let Some(name) = declarator.and_then(|it| declarator_name(it, source)) {
        return name;
    }
    if let Some(operator) = node.child_by_field_name("operator") {
        return format!("operator {}", node_text(operator, source));
    }
    // Kotlin nodes without a name field.
    let name = match node.kind() {
        "secondary_constructor" => "constructor",
        "anonymous_initializer" => "init",
        "getter" => "get",
        "setter" => "set",
        // C#
        "conversion_operator_declaration" => "operator",
        "arrow_expression_clause" => "get",
        _ => return assigned_name(node, source).unwrap_or_else(|| "<anonymous>".into()),
    };
    name.to_string()
}

/// The name of the variable, field, or key that a function is assigned to.
fn assigned_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut parent = node.parent()?;
    while matches!(
        parent.kind(),
        "parenthesized_expression" | "as_expression" | "satisfies_expression" | "expression_list"
    ) && parent.named_child(0).map(|child| child.start_byte()) <= Some(node.start_byte())
    {
        parent = parent.parent()?;
    }
    let name = match parent.kind() {
        "variable_declarator"
        | "public_field_definition"
        | "const_item"
        | "static_item"
        | "var_spec" => parent.child_by_field_name("name"),
        "field_definition" => parent.child_by_field_name("property"),
        "pair" => parent.child_by_field_name("key"),
        "assignment_expression" | "assignment" | "short_var_declaration" => {
            parent.child_by_field_name("left")
        }
        "let_declaration" => parent.child_by_field_name("pattern"),
        "init_declarator" => parent.child_by_field_name("declarator"),
        // Kotlin
        "property_declaration" => {
            let mut cursor = parent.walk();
            let variable = parent
                .named_children(&mut cursor)
                .find(|child| child.kind() == "variable_declaration");
            variable.and_then(|variable| variable.named_child(0))
        }
        _ => None,
    }?;
    let name = node_text(name, source).trim_matches(['"', '\'']);
    // Patterns such as `{ a, b }` name no single thing.
    let is_name = |ch: char| ch.is_alphanumeric() || "_$#.-".contains(ch);
    (!name.is_empty() && name.chars().all(is_name)).then(|| name.to_string())
}

fn declarator_name(node: Node<'_>, source: &str) -> Option<String> {
    if matches!(
        node.kind(),
        "identifier" | "field_identifier" | "type_identifier" | "destructor_name"
    ) {
        return Some(node_text(node, source).to_string());
    }
    if let Some(declarator) = node.child_by_field_name("declarator") {
        if let Some(name) = declarator_name(declarator, source) {
            return Some(name);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(name) = declarator_name(child, source) {
            return Some(name);
        }
    }
    None
}

fn spanned_lines(node: Node<'_>) -> u32 {
    let start = node.start_position().row as u32;
    let end = node.end_position().row as u32;
    end.saturating_sub(start) + 1
}

fn kind_in(kind: &str, kinds: &[&str]) -> bool {
    kinds.contains(&kind)
}
