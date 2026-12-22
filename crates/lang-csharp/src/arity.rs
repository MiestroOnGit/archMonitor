//! Types that differ only in their number of type parameters, such as `Option`
//! and `Option<T>`. C# treats them as two types.

use crate::syntax::{child_of_kind, named_children};
use archmonitor_plugin_api::TypeFact;
use extract_common::TypeLookup;
use tree_sitter::Node;

/// `` Option`1 `` for `Option<T>`, as .NET metadata spells it.
pub(crate) fn metadata_segment(declaration: Node<'_>, name: &str) -> String {
    let arity = child_of_kind(declaration, "type_parameter_list")
        .map_or(0, |list| count_of(list, "type_parameter"));
    match arity {
        0 => name.to_string(),
        _ => format!("{name}`{arity}"),
    }
}

/// The qualified name inside the type id, which keeps the arity of each part.
pub(crate) fn metadata_name(ty: &TypeFact) -> &str {
    let without_line = ty.id.as_str().rsplit_once(':').map_or("", |(rest, _)| rest);
    without_line.rsplit_once(':').map_or("", |(_, name)| name)
}

fn arity_of(ty: &TypeFact) -> usize {
    let name = metadata_name(ty).rsplit('.').next().unwrap_or_default();
    name.split_once('`')
        .and_then(|(_, arity)| arity.parse().ok())
        .unwrap_or(0)
}

/// How many type arguments a name in a base list has.
pub(crate) fn argument_count(node: Node<'_>) -> usize {
    if let Some(name) = node.child_by_field_name("name") {
        return argument_count(name);
    }
    child_of_kind(node, "type_argument_list").map_or(0, |list| {
        // `Repo<,>` has no named children, but a base list cannot hold it.
        named_children(list).len()
    })
}

fn count_of(list: Node<'_>, kind: &str) -> usize {
    named_children(list)
        .iter()
        .filter(|child| child.kind() == kind)
        .count()
}

/// A type name as code uses it. Only a base list tells the arity.
#[derive(Clone, Copy)]
pub(crate) struct WantedType<'a> {
    pub(crate) name: &'a str,
    pub(crate) arity: Option<usize>,
}

impl WantedType<'_> {
    pub(crate) fn matches(&self, ty: &TypeFact) -> bool {
        self.arity.is_none_or(|arity| arity_of(ty) == arity)
    }

    /// The type of this arity with the given qualified name.
    pub(crate) fn qualified(&self, name: &str, types: &TypeLookup<'_>) -> Option<TypeFact> {
        let mut found = types.qualified(name).iter();
        found.find(|ty| self.matches(ty)).map(|ty| (*ty).clone())
    }
}
