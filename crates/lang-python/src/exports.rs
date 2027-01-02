//! Only an unmodified literal __all__ or explicit package re-exports
//! establish a public surface. Dynamic bindings cannot prove a name private.
use crate::pending::{Pending, PendingImport};
use crate::syntax::import_name_and_alias;
use archmonitor_plugin_api::{LanguageFacts, PrivatePythonImport, SourceFile};
use extract_common::{node_text, walk_named};
use std::collections::HashSet;
use std::path::Path;
use tree_sitter::Node;

pub(crate) fn public_names(file: &SourceFile, root: Node<'_>) -> Option<HashSet<String>> {
    let source = &file.contents;
    if source.contains("__all__") {
        let mut mentions = 0;
        walk_named(root, &mut |node| {
            if node.kind() == "identifier" && node_text(node, source) == "__all__" {
                mentions += 1;
            }
        });
        if mentions != 0 {
            return (mentions == 1)
                .then(|| literal_names(root, source))
                .flatten();
        }
    }
    if !file.relative_path.ends_with("__init__.py") {
        return None;
    }
    let mut exports = HashSet::new();
    let mut facade = false;
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        match node.kind() {
            "import_from_statement" | "import_statement" => {
                if node
                    .child_by_field_name("module_name")
                    .is_some_and(|module| node_text(module, source) == "__future__")
                {
                    continue;
                }
                if node_text(node, source).contains('*') {
                    return None;
                }
                let mut cursor = node.walk();
                for binding in node.children_by_field_name("name", &mut cursor) {
                    let (_, name) = import_name_and_alias(binding, source);
                    exports.insert(name);
                }
                facade = true;
            }
            "function_definition" | "class_definition" => {
                let name = node_text(node.child_by_field_name("name")?, source);
                if name == "__getattr__" {
                    return None;
                }
                exports.insert(name.into());
            }
            "comment" => (),
            "expression_statement" if node.named_child(0)?.kind() == "string" => (),
            _ => return None,
        }
    }
    facade.then_some(exports)
}

fn literal_names(root: Node<'_>, source: &str) -> Option<HashSet<String>> {
    let mut cursor = root.walk();
    for item in root.named_children(&mut cursor) {
        if item.kind() != "expression_statement" {
            continue;
        }
        let assignment = item.named_child(0)?;
        if assignment.kind() != "assignment"
            || node_text(assignment.child_by_field_name("left")?, source) != "__all__"
        {
            continue;
        }
        let value = assignment.child_by_field_name("right")?;
        if !matches!(value.kind(), "list" | "tuple") {
            return None;
        }
        let mut values = HashSet::new();
        let mut cursor = value.walk();
        for child in value
            .named_children(&mut cursor)
            .filter(|n| n.kind() != "comment")
        {
            if child.kind() != "string" {
                return None;
            }
            let text = node_text(child, source);
            let quote = text.chars().next().filter(|ch| matches!(ch, '\'' | '"'))?;
            let name = text.strip_prefix(quote)?.strip_suffix(quote)?;
            if name.contains(['\\', quote]) {
                return None;
            }
            values.insert(name.into());
        }
        return Some(values);
    }
    None
}

pub(crate) fn check_import(
    pending: &Pending,
    import: &PendingImport,
    target: &Path,
    facts: &mut LanguageFacts,
) {
    let Some(parent) = target.parent() else {
        return;
    };
    if import.from_file.starts_with(parent) || import.names.is_empty() {
        return;
    }
    let facade = parent.join("__init__.py");
    let module = crate::modules::module_matches(&import.module, target).then_some(target);
    for declaration in module.into_iter().chain([facade.as_path()]) {
        let Some(exports) = pending.exports.get(declaration) else {
            continue;
        };
        let hidden = import
            .names
            .iter()
            .find(|(name, _)| name != "*" && !exports.contains(name));
        if let Some((name, _)) = hidden {
            facts.private_python_imports.push(PrivatePythonImport {
                from_file: import.from_file.clone(),
                line: import.line,
                to_file: target.into(),
                name: name.clone(),
                declaration: declaration.into(),
            });
            break;
        }
    }
}
