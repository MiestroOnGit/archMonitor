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
    if source.is_empty() {
        return 0;
    }
    let comment_ranges = comment_ranges(tree.root_node());
    source
        .lines()
        .enumerate()
        .filter(|(index, line)| line_counts_as_code(source, *index, line, &comment_ranges))
        .count() as u32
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

fn is_comment_node(node: Node<'_>) -> bool {
    node.kind().contains("comment")
}

fn line_counts_as_code(
    source: &str,
    line_index: usize,
    line: &str,
    comment_ranges: &[(usize, usize)],
) -> bool {
    if line.chars().all(char::is_whitespace) {
        return true;
    }
    let Some(line_start) = line_start_byte(source, line_index) else {
        return true;
    };
    line.char_indices().any(|(offset, ch)| {
        !ch.is_whitespace() && !byte_in_comment(line_start + offset, comment_ranges)
    })
}

fn line_start_byte(source: &str, line_index: usize) -> Option<usize> {
    if line_index == 0 {
        return Some(0);
    }
    let mut seen = 0;
    for (index, ch) in source.char_indices() {
        if ch == '\n' {
            seen += 1;
            if seen == line_index {
                return Some(index + 1);
            }
        }
    }
    None
}

fn byte_in_comment(byte: usize, comment_ranges: &[(usize, usize)]) -> bool {
    comment_ranges
        .iter()
        .any(|(start, end)| byte >= *start && byte < *end)
}
