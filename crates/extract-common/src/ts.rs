use archmonitor_plugin_api::{ParseDiagnostic, SourceFile};
use tree_sitter::{Language, Node, Parser, Tree, TreeCursor};

#[derive(Debug, thiserror::Error)]
pub enum ParseFailure {
    #[error("tree-sitter could not load language")]
    Language,
    #[error("tree-sitter returned no tree")]
    EmptyTree,
}

/// Convert a grammar `LANGUAGE` constant into a tree-sitter [`Language`].
pub fn language_from_fn(language: impl Into<Language>) -> Language {
    language.into()
}

pub fn parse_source(language: Language, source: &str) -> Result<Tree, ParseFailure> {
    let mut parser = Parser::new();
    parser
        .set_language(&language)
        .map_err(|_| ParseFailure::Language)?;
    parser.parse(source, None).ok_or(ParseFailure::EmptyTree)
}

pub fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

pub fn has_error_nodes(tree: &Tree) -> bool {
    tree.root_node().has_error()
}

/// Record parse recovery. Callers still extract whatever facts the tree yields.
pub fn collect_error_diagnostics(file: &SourceFile, tree: &Tree) -> Vec<ParseDiagnostic> {
    let mut diagnostics = Vec::new();
    if !has_error_nodes(tree) {
        return diagnostics;
    }
    let mut cursor = tree.walk();
    collect_errors(&mut cursor, file, &mut diagnostics);
    if diagnostics.is_empty() {
        diagnostics.push(ParseDiagnostic {
            file: file.relative_path.clone(),
            line: None,
            message: "tree-sitter recovered from parse errors".to_string(),
        });
    }
    diagnostics
}

fn collect_errors(cursor: &mut TreeCursor<'_>, file: &SourceFile, out: &mut Vec<ParseDiagnostic>) {
    loop {
        let node = cursor.node();
        if node.is_error() || node.is_missing() {
            out.push(ParseDiagnostic {
                file: file.relative_path.clone(),
                line: Some(node.start_position().row as u32 + 1),
                message: if node.is_missing() {
                    format!("missing {}", node.kind())
                } else {
                    "syntax error".to_string()
                },
            });
        }
        if cursor.goto_first_child() {
            collect_errors(cursor, file, out);
            cursor.goto_parent();
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
}

/// Depth-first walk over named nodes.
pub fn walk_named<'a, F>(node: Node<'a>, visit: &mut F)
where
    F: FnMut(Node<'a>),
{
    if node.is_named() {
        visit(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_named(child, visit);
    }
}

/// A reference to a generic parameter does not name a project type, even if
/// the enclosing package has a class of that name.
pub fn is_type_parameter(node: Node<'_>, name: &str, source: &str) -> bool {
    let mut parent = node.parent();
    while let Some(context) = parent {
        if !context.kind().ends_with("_declaration") {
            parent = context.parent();
            continue;
        }
        let mut cursor = context.walk();
        let lists = context
            .named_children(&mut cursor)
            .filter(|n| matches!(n.kind(), "type_parameters" | "type_parameter_list"));
        for list in lists {
            let mut cursor = list.walk();
            let mut params = list.named_children(&mut cursor);
            if params.any(|p| {
                p.child_by_field_name("name")
                    .or_else(|| p.named_child(0))
                    .is_some_and(|token| node_text(token, source) == name)
            }) {
                return true;
            }
        }
        parent = context.parent();
    }
    false
}
