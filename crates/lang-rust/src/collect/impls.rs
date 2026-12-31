//! Who implements a trait: `impl` blocks, derives, and macros that write them.

use super::macros::{impls_in_tokens, segments};
use crate::paths::{children, line_of, named_children, type_path_segments, type_site, UseItem};
use crate::pending::{Implementor, PendingImpl};
use crate::scope::Scope;
use extract_common::{node_text, Node};
use std::path::Path;

/// Derives of the standard library, whose traits are not the project's own.
const STANDARD_DERIVES: &[&str] = &[
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Eq",
    "Hash",
    "Ord",
    "PartialEq",
    "PartialOrd",
];

pub(crate) struct ImplSource<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) scope: &'a Scope,
    pub(crate) aliases: &'a [UseItem],
}

impl ImplSource<'_> {
    fn pending(&self, node: Node<'_>, trait_path: Vec<String>, by: Implementor) -> PendingImpl {
        PendingImpl {
            from_module: self.scope.module.clone(),
            from_file: self.file.to_path_buf(),
            line: line_of(node),
            trait_path,
            trait_site: None,
            implementor: by,
            type_site: None,
            aliases: self.aliases.to_vec(),
        }
    }

    /// `impl Trait for Type`.
    pub(crate) fn impl_block(&self, node: Node<'_>) -> Option<PendingImpl> {
        let trait_node = node.child_by_field_name("trait")?;
        if is_negative_impl(node) {
            return None;
        }
        let ty = node.child_by_field_name("type")?;
        let trait_path = type_path_segments(trait_node, self.source);
        let by = self.implementor(node, ty, trait_path.last()?);
        let mut pending = self.pending(node, trait_path, by);
        // Blanket and forwarding impls keep their source semantics.
        if matches!(pending.implementor, Implementor::Type { text: Some(_), .. }) {
            pending.trait_site = type_site(self.file, trait_node);
            pending.type_site = type_site(self.file, ty);
        }
        Some(pending)
    }

    fn implementor(&self, node: Node<'_>, ty: Node<'_>, trait_name: &str) -> Implementor {
        let path = type_path_segments(ty, self.source);
        let bounds = ["type_parameters", "where_clause"].map(|kind| child_of_kind(node, kind));
        let is_forwarding = [Some(ty)]
            .into_iter()
            .chain(bounds)
            .flatten()
            .any(|part| names_type(part, trait_name, self.source));
        let is_parameter = is_type_parameter(node, &path, self.source);
        if is_parameter && !is_forwarding {
            return Implementor::Open;
        }
        let is_named = matches!(
            ty.kind(),
            "type_identifier" | "scoped_type_identifier" | "generic_type" | "reference_type"
        );
        let text = node_text(ty, self.source).to_string();
        Implementor::Type {
            path: if is_named { path } else { Vec::new() },
            text: (!is_forwarding).then_some(text),
        }
    }

    /// `#[derive(Describe)]`. A derive macro has the name of its trait.
    pub(crate) fn derives(&self, item: Node<'_>) -> Vec<PendingImpl> {
        let Some(name) = item.child_by_field_name("name") else {
            return Vec::new();
        };
        let name = node_text(name, self.source).to_string();
        let mut found = Vec::new();
        let mut previous = item.prev_named_sibling();
        while let Some(node) = previous.filter(|node| is_attribute_or_comment(node.kind())) {
            let paths = derived_traits(node_text(node, self.source));
            found.extend(paths.into_iter().map(|path| {
                let by = Implementor::Type {
                    path: vec![name.clone()],
                    text: Some(name.clone()),
                };
                self.pending(item, path, by)
            }));
            previous = node.prev_named_sibling();
        }
        found
    }

    /// `impl Zero for $t` in a macro. The source does not show how many types that
    /// makes.
    pub(crate) fn in_macro(&self, node: Node<'_>) -> Vec<PendingImpl> {
        impls_in_tokens(node_text(node, self.source))
            .into_iter()
            .map(|path| self.pending(node, path, Implementor::Open))
            .collect()
    }
}

fn is_attribute_or_comment(kind: &str) -> bool {
    matches!(kind, "attribute_item" | "line_comment" | "block_comment")
}

/// `impl<T: Debug> Named for T` or `for &T` covers every type that fits.
fn is_type_parameter(node: Node<'_>, path: &[String], source: &str) -> bool {
    let ([name], Some(list)) = (path, node.child_by_field_name("type_parameters")) else {
        return false;
    };
    named_children(list).into_iter().any(|parameter| {
        let declared = parameter.child_by_field_name("name");
        declared.is_some_and(|declared| node_text(declared, source) == name)
    })
}

fn child_of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut children = named_children(node).into_iter();
    children.find(|child| child.kind() == kind)
}

fn names_type(node: Node<'_>, name: &str, source: &str) -> bool {
    let is_name = node.kind() == "type_identifier" && node_text(node, source) == name;
    let mut children = named_children(node).into_iter();
    is_name || children.any(|child| names_type(child, name, source))
}

fn is_negative_impl(node: Node<'_>) -> bool {
    children(node).iter().any(|child| child.kind() == "!")
}

/// The traits in `#[derive(…)]`, also inside `#[cfg_attr(…, derive(…))]`.
fn derived_traits(attribute: &str) -> Vec<Vec<String>> {
    let lists = attribute.split("derive(").skip(1);
    lists
        .filter_map(|rest| rest.split(')').next())
        .flat_map(|list| list.split(','))
        .map(|path| segments(path.trim()))
        .filter(|path| {
            let name = path.last().map(String::as_str);
            name.is_some_and(|name| !STANDARD_DERIVES.contains(&name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::derived_traits;

    fn joined(paths: Vec<Vec<String>>) -> Vec<String> {
        paths.iter().map(|path| path.join("::")).collect()
    }

    #[test]
    fn derives_name_their_traits() {
        for (attribute, expected) in [
            (
                "#[derive(Debug, Describe, shop::Port)]",
                vec!["Describe", "shop::Port"],
            ),
            ("#[cfg_attr(feature = \"x\", derive(Port))]", vec!["Port"]),
            ("#[derive(Clone)]", vec![]),
            ("#[derivative(Debug)]", vec![]),
        ] {
            assert_eq!(joined(derived_traits(attribute)), expected, "{attribute}");
        }
    }
}
