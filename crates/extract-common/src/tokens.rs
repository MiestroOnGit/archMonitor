use archmonitor_plugin_api::{SourceToken, TokenKind};
use tree_sitter::{Language, Node};

use crate::metrics::is_comment_node;
use crate::ts::{node_text, parse_source};

/// Imports say what a file needs, and files with the same needs repeat them.
const IMPORTS: &[&str] = &[
    "future_import_statement",
    "import",
    "import_declaration",
    "import_from_statement",
    "import_statement",
    "package_clause",
    "package_declaration",
    "package_header",
    "preproc_include",
    "use_declaration",
    "using_directive",
];

/// The code of a file without comments and imports, in source order.
pub fn tokens_in(language: Language, source: &str) -> Vec<SourceToken> {
    tokens_with(language, source, |node| {
        let children = node.children(&mut node.walk()).collect::<Vec<_>>();
        children.into_iter().map(|child| (child, false)).collect()
    })
}

/// Like `tokens_in`, for a language that marks test code inside a file. `children_of`
/// lists the children of a node, each with whether only a test build compiles it.
pub fn tokens_with(
    language: Language,
    source: &str,
    children_of: impl for<'a> Fn(Node<'a>) -> Vec<(Node<'a>, bool)>,
) -> Vec<SourceToken> {
    let Ok(tree) = parse_source(language, source) else {
        return Vec::new();
    };
    let mut tokens = Vec::new();
    // Not a recursion, because this looks at every leaf of deeply nested code.
    let mut nodes = vec![(tree.root_node(), false)];
    while let Some((node, in_test)) = nodes.pop() {
        if is_comment_node(node) || node.is_named() && IMPORTS.contains(&node.kind()) {
            continue;
        }
        if node.child_count() > 0 {
            let children = children_of(node).into_iter().rev();
            nodes.extend(children.map(|(child, gated)| (child, in_test || gated)));
            continue;
        }
        let text = node_text(node, source).trim();
        if !text.is_empty() {
            tokens.push(SourceToken {
                text: text.to_string(),
                line: node.start_position().row as u32 + 1,
                kind: kind_of(node),
                in_test,
            });
        }
    }
    tokens
}

fn kind_of(node: Node<'_>) -> TokenKind {
    const LITERALS: &[&str] = &["string", "char", "number", "integer", "float", "literal"];
    let kind = node.kind();
    if !node.is_named() {
        TokenKind::Other
    } else if kind.ends_with("identifier") {
        TokenKind::Name
    } else if LITERALS.iter().any(|part| kind.contains(part)) {
        TokenKind::Literal
    } else {
        TokenKind::Other
    }
}
