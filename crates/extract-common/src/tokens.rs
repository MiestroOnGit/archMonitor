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
    let mut parts = vec![(Part::Node(tree.root_node()), false)];
    while let Some((part, in_test)) = parts.pop() {
        let (text, row, kind) = match part {
            Part::Node(node) if is_left_out(node) => continue,
            Part::Node(node) if node.child_count() > 0 => {
                let inside = parts_of(node, source, children_of(node)).into_iter().rev();
                parts.extend(inside.map(|(part, gated)| (part, in_test || gated)));
                continue;
            }
            Part::Node(node) => (
                node_text(node, source),
                node.start_position().row,
                kind_of(node),
            ),
            Part::Text(text, row) => (text, row, TokenKind::Literal),
        };
        let text = text.trim();
        if !text.is_empty() {
            tokens.push(SourceToken {
                text: text.to_string(),
                line: row as u32 + 1,
                kind,
                in_test,
            });
        }
    }
    tokens
}

/// A piece of a syntax node.
enum Part<'a> {
    Node(Node<'a>),
    /// Text that belongs to no child, and its first row. Some grammars give a string
    /// with an escape in it no other node for the rest of its text.
    Text(&'a str, usize),
}

fn is_left_out(node: Node<'_>) -> bool {
    is_comment_node(node) || node.is_named() && IMPORTS.contains(&node.kind())
}

/// The children of a node and the text between them, in order.
fn parts_of<'a>(
    node: Node<'a>,
    source: &'a str,
    children: Vec<(Node<'a>, bool)>,
) -> Vec<(Part<'a>, bool)> {
    let mut parts = Vec::with_capacity(children.len());
    let (mut at, mut row) = (node.start_byte(), node.start_position().row);
    let text = |at: usize, end: usize, row: usize| {
        let text = source.get(at..end)?;
        // A backslash at the end of a line only joins it to the next.
        let has_text = text.contains(|ch: char| !ch.is_whitespace() && ch != '\\');
        let blank = text.len() - text.trim_start().len();
        let row = row + text[..blank].matches('\n').count();
        has_text.then_some((Part::Text(text, row), false))
    };
    for (child, gated) in children {
        parts.extend(text(at, child.start_byte(), row));
        (at, row) = (child.end_byte(), child.end_position().row);
        parts.push((Part::Node(child), gated));
    }
    parts.extend(text(at, node.end_byte(), row));
    parts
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
