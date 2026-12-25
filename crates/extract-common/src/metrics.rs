use archmonitor_plugin_api::{physical_line_count, FileMetrics};
use tree_sitter::{Language, Node, Tree};

use crate::ts::parse_source;

/// Parse `source` and count physical lines plus lines that are not comment-only.
pub fn metrics_for_parsed_file(language: Language, source: &str) -> FileMetrics {
    match parse_source(language, source) {
        Ok(tree) => metrics_from_tree(source, &tree),
        Err(_) => FileMetrics::physical(source),
    }
}

/// Count lines using comment nodes already present on `tree`.
pub fn metrics_from_tree(source: &str, tree: &Tree) -> FileMetrics {
    FileMetrics {
        line_count: physical_line_count(source),
        code_line_count: code_line_count(source, tree),
    }
}

fn code_line_count(source: &str, tree: &Tree) -> u32 {
    let comments = comment_ranges(tree.root_node());
    let mut start = 0;
    let mut count = 0;
    for line in source.split_inclusive('\n') {
        if line_counts_as_code(line, start, &comments) {
            count += 1;
        }
        start += line.len();
    }
    count
}

fn comment_ranges(root: Node<'_>) -> Vec<(usize, usize)> {
    let nodes = comment_nodes(root).into_iter();
    nodes
        .map(|node| (node.start_byte(), node.end_byte()))
        .collect()
}

pub(crate) fn comment_nodes(root: Node<'_>) -> Vec<Node<'_>> {
    let mut nodes = Vec::new();
    collect_comment_nodes(root, &mut nodes);
    nodes
}

fn collect_comment_nodes<'a>(node: Node<'a>, nodes: &mut Vec<Node<'a>>) {
    if is_comment_node(node) {
        nodes.push(node);
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comment_nodes(child, nodes);
    }
}

pub(crate) fn is_comment_node(node: Node<'_>) -> bool {
    node.kind().contains("comment")
}

/// A line is a comment when all its text lies inside comments. Blank lines count
/// as code.
fn line_counts_as_code(line: &str, start: usize, comments: &[(usize, usize)]) -> bool {
    let mut text = line
        .char_indices()
        .filter(|(_, ch)| !ch.is_whitespace())
        .map(|(offset, _)| start + offset)
        .peekable();
    text.peek().is_none() || text.any(|byte| !byte_in_comment(byte, comments))
}

/// `comments` are in source order and do not overlap.
fn byte_in_comment(byte: usize, comments: &[(usize, usize)]) -> bool {
    let next = comments.partition_point(|(_, end)| *end <= byte);
    comments.get(next).is_some_and(|(start, _)| *start <= byte)
}
