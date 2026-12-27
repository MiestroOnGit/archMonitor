//! What a frontend says about names, expressions, and types.

use crate::ts::node_text;
use tree_sitter::Node;

/// How a name looks for its function.
#[derive(Clone, Copy, Debug)]
pub enum Naming<'t> {
    /// It stands for no function.
    Nothing,
    /// It only says where a function is, as in an import. The code that uses the function
    /// has the name, too.
    Mention,
    /// The same, but the import gives it another name.
    Renamed,
    /// It is a member of what this expression gives, or of the type that it names.
    Member(Node<'t>),
    /// The same, but a member of the value itself and not of one that it wraps, as for `.`
    /// in C++.
    Direct(Node<'t>),
    /// It is a function outside of all types.
    Free,
    /// The same, in the module that this expression names.
    InModule(Node<'t>),
    /// It is in the type or the module that this expression names, as for `::` in C++.
    Within(Node<'t>),
    /// It is a member of the types around it, or a function outside of all types.
    Around,
    /// Any function may have it.
    Any,
}

/// What an expression gives.
#[derive(Clone, Copy, Debug)]
pub enum Value<'t> {
    This,
    /// A variable, or the name of a type.
    Name(Node<'t>),
    /// A member of an expression, by its name.
    Member(Node<'t>, Node<'t>),
    /// What a call of this function or type gives.
    Call(Node<'t>),
    /// A value of this type.
    Of(Node<'t>),
    /// The same as another expression, as for one in parentheses.
    Same(Node<'t>),
    /// Something that is not from the project, such as a number.
    Outside,
    Unknown,
}

/// A type as the code writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Written {
    Named {
        /// The short name.
        name: String,
        /// Other names in it, such as `Cart` of `Box<Cart>`.
        inner: Vec<String>,
    },
    /// The type around it: `Self`.
    Own,
    /// A type that is not from the project, such as `int`.
    Outside,
    #[default]
    Unknown,
}

impl Written {
    /// The type that this node names. `through` are the kinds of nodes that change nothing
    /// about its functions, such as a reference.
    pub fn read(mut ty: Node<'_>, source: &str, through: &[&str]) -> Self {
        let whole = ty;
        loop {
            let kind = ty.kind();
            let next = if ty.child_count() == 0 && kind.ends_with("identifier") {
                let name = node_text(ty, source).to_string();
                let mut inner = Vec::new();
                names_in(whole, source, &mut inner);
                return Self::Named { name, inner };
            } else if through.contains(&kind) {
                let inner = ty.child_by_field_name("type");
                inner.or_else(|| last_named(ty))
            } else if kind.starts_with("generic") || kind.starts_with("template") {
                let name = ty.child_by_field_name("type");
                let name = name.or_else(|| ty.child_by_field_name("name"));
                name.or_else(|| ty.named_child(0))
            } else if kind.contains("qualified") || kind.starts_with("scoped") {
                ty.child_by_field_name("name").or_else(|| last_named(ty))
            } else {
                None
            };
            match next {
                Some(next) => ty = next,
                None => return Self::Unknown,
            }
        }
    }

    /// The short name, if the type has one.
    pub fn name(self) -> Option<String> {
        match self {
            Self::Named { name, .. } => Some(name),
            _ => None,
        }
    }
}

pub fn last_named(node: Node<'_>) -> Option<Node<'_>> {
    let last = node.named_child_count().checked_sub(1)?;
    node.named_child(last as _)
}

fn names_in(node: Node<'_>, source: &str, names: &mut Vec<String>) {
    if node.child_count() == 0 && node.kind().ends_with("identifier") {
        names.push(node_text(node, source).to_string());
    }
    for child in node.named_children(&mut node.walk()) {
        names_in(child, source, names);
    }
}
