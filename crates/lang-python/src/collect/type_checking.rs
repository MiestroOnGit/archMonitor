//! Code that only a type checker reads, below `if TYPE_CHECKING:`.

use super::FileCollector;
use extract_common::node_text;
use tree_sitter::Node;

const FLAG: &str = "TYPE_CHECKING";

impl FileCollector<'_> {
    /// Whether the running program never gets to `node`.
    pub(super) fn is_for_type_checks(&self, node: Node<'_>) -> bool {
        let mut child = node;
        while let Some(parent) = child.parent() {
            let is_branch = matches!(parent.kind(), "if_statement" | "elif_clause");
            if is_branch && self.branch_needs_flag(parent, child) {
                return true;
            }
            child = parent;
        }
        false
    }

    /// `child` is a part of `branch`: the body, or a later `elif` or `else`.
    fn branch_needs_flag<'tree>(&self, branch: Node<'tree>, child: Node<'tree>) -> bool {
        let condition_of = |node: Node<'tree>| node.child_by_field_name("condition");
        if branch.child_by_field_name("consequence") == Some(child) {
            return condition_of(branch).is_some_and(|it| self.needs_flag(it, true));
        }
        // Each condition before this `elif` or `else` was false.
        let mut cursor = branch.walk();
        let earlier = branch
            .children_by_field_name("alternative", &mut cursor)
            .take_while(|it| *it != child);
        let mut conditions = [branch].into_iter().chain(earlier).filter_map(condition_of);
        conditions.any(|it| self.needs_flag(it, false))
    }

    /// Whether `condition` can only have this `value` when the flag is set.
    fn needs_flag(&self, condition: Node<'_>, value: bool) -> bool {
        let field = |name| condition.child_by_field_name(name);
        match condition.kind() {
            "identifier" | "attribute" => value && self.is_flag(condition),
            "not_operator" => field("argument").is_some_and(|it| self.needs_flag(it, !value)),
            "parenthesized_expression" => condition
                .named_child(0)
                .is_some_and(|it| self.needs_flag(it, value)),
            "boolean_operator" => {
                let is_and = field("operator").is_some_and(|it| it.kind() == "and");
                let mut sides = ["left", "right"].into_iter().filter_map(field);
                // `a and b` is true when both are, and false when either is.
                if is_and == value {
                    sides.any(|it| self.needs_flag(it, value))
                } else {
                    sides.all(|it| self.needs_flag(it, value))
                }
            }
            _ => false,
        }
    }

    /// `TYPE_CHECKING`, `typing.TYPE_CHECKING`, or an alias of it.
    fn is_flag(&self, name: Node<'_>) -> bool {
        let text = node_text(name, self.source);
        let aliases = self.pending.aliases.get(&self.file.relative_path);
        let imported = aliases.and_then(|aliases| aliases.get(text));
        let full = imported.map_or(text, String::as_str);
        full.rsplit('.').next() == Some(FLAG)
    }
}
