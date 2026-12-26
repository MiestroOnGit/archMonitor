use archmonitor_plugin_api::SourceComment;
use tree_sitter::{Language, Node, Tree};

use crate::metrics::comment_nodes;
use crate::ts::{node_text, parse_source};

/// Every comment of a file, in source order.
pub fn comments_in(language: Language, source: &str) -> Vec<SourceComment> {
    let Ok(tree) = parse_source(language, source) else {
        return Vec::new();
    };
    comments_from_tree(source, &tree)
}

/// The comments on `tree`, with their text and the code beside them from
/// `source`. The tree may come from a text that differs outside the comments.
pub(crate) fn comments_from_tree(source: &str, tree: &Tree) -> Vec<SourceComment> {
    let nodes = comment_nodes(tree.root_node()).into_iter();
    nodes
        .map(|node| SourceComment {
            text: node_text(node, source).trim_end().to_string(),
            line: node.start_position().row as u32 + 1,
            beside_code: is_beside_code(node, source),
        })
        .collect()
}

fn is_beside_code(node: Node<'_>, source: &str) -> bool {
    let before = source[..node.start_byte()].rsplit('\n').next();
    let before = before.unwrap_or_default().trim();
    // The comment node may include its line break.
    let end = node.start_byte() + node_text(node, source).trim_end().len();
    let after = source[end..].lines().next().unwrap_or_default().trim();
    // `{/* comment */}` is how JSX writes a comment on a line of its own.
    !(before.is_empty() && after.is_empty() || before == "{" && after == "}")
}

#[cfg(test)]
mod tests {
    use super::is_beside_code;
    use crate::metrics::comment_nodes;
    use crate::ts::parse_source;

    #[test]
    fn comments_know_whether_code_is_beside_them() {
        let source = "// alone\nstatic A: u8; // beside\n/* before */ static B: u8;\n/* two\n lines */\nstatic S: &str = \"// no\";\n/// doc\n";
        let language = tree_sitter_rust::LANGUAGE.into();
        let tree = parse_source(language, source).unwrap();
        let nodes = comment_nodes(tree.root_node()).into_iter();
        let beside: Vec<bool> = nodes.map(|node| is_beside_code(node, source)).collect();
        assert_eq!(beside, [false, true, true, false, false]);
    }
}
