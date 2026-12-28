//! What a frontend says about the declarations in a file.

use tree_sitter::Node;

/// A function that a node declares.
pub struct Named<'t> {
    pub name: Node<'t>,
    /// The types of its parameters, if several functions may share a name.
    pub parameters: Option<Vec<String>>,
    /// The least and the greatest number of arguments, if a call must have as many.
    pub arguments: Option<(u32, u32)>,
    /// The type that it returns.
    pub returns: Option<Node<'t>>,
    /// Whether something that is not in the code may call it.
    pub is_entry_point: bool,
    /// Whether it is there for values of other types than the one around it, too.
    pub is_extension: bool,
    /// Whether the function itself is somewhere else, as for a prototype in C.
    pub is_prototype: bool,
    pub overrides: Overrides,
}

impl<'t> Named<'t> {
    pub fn new(name: Node<'t>) -> Self {
        Self {
            name,
            parameters: None,
            arguments: None,
            returns: None,
            is_entry_point: false,
            is_extension: false,
            is_prototype: false,
            overrides: Overrides::Unknown,
        }
    }
}

/// Whether a function stands for one of a supertype, so that a call of that one may reach
/// it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Overrides {
    /// The code says so.
    Yes,
    /// The code names the type with the other one.
    In(String),
    No,
    /// It does if a supertype has a function of its name. One that is not in the project
    /// may have it.
    #[default]
    Unknown,
}

/// A type by its short name. Types that share one count as one.
#[derive(Debug)]
pub struct TypeDeclaration {
    pub name: String,
    pub supertypes: Vec<String>,
    pub kind: TypeKind,
}

/// What a name says about the functions of its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
    /// They are in the type and its supertypes.
    Class,
    /// They may be in any type, because types implement this one without naming it.
    Open,
    /// The name stands for another type, as an alias and a type parameter do.
    Alias,
}

impl TypeDeclaration {
    pub fn class(name: &str, supertypes: Vec<String>) -> Self {
        Self {
            name: name.to_string(),
            supertypes,
            kind: TypeKind::Class,
        }
    }

    pub fn open(name: &str, supertypes: Vec<String>) -> Self {
        Self {
            kind: TypeKind::Open,
            ..Self::class(name, supertypes)
        }
    }

    pub fn alias(name: &str) -> Self {
        Self {
            kind: TypeKind::Alias,
            ..Self::class(name, Vec::new())
        }
    }
}

/// A variable, a parameter, or a field.
#[derive(Clone, Copy)]
pub struct Variable<'t> {
    pub name: Node<'t>,
    pub ty: Option<Node<'t>>,
    pub value: Option<Node<'t>>,
    /// Whether the type around it has it.
    pub is_field: bool,
    /// Whether it may be a function, as `handler_fn on_close;` with a `typedef` in C.
    pub may_be_function: bool,
}

impl<'t> Variable<'t> {
    /// A variable whose type nothing tells.
    pub fn new(name: Node<'t>) -> Self {
        Self {
            name,
            ty: None,
            value: None,
            is_field: false,
            may_be_function: false,
        }
    }

    pub fn of(name: Node<'t>, ty: Option<Node<'t>>, value: Option<Node<'t>>) -> Self {
        Self {
            ty,
            value,
            ..Self::new(name)
        }
    }

    pub fn field(self, is_field: bool) -> Self {
        Self { is_field, ..self }
    }
}

/// The variables that a pattern binds, none of which has a known type.
pub fn bound_in<'t>(pattern: Node<'t>) -> Vec<Variable<'t>> {
    let mut found = Vec::new();
    add_bound(pattern, &mut found);
    found
}

fn add_bound<'t>(pattern: Node<'t>, found: &mut Vec<Variable<'t>>) {
    let kind = pattern.kind();
    let is_name = kind == "identifier" || kind.starts_with("shorthand");
    if is_name && pattern.child_count() == 0 {
        found.push(Variable::new(pattern));
    }
    // `Some` of `Some(cart)`, and the value of `{ cart = other }`.
    let others = ["type", "right"].map(|field| pattern.child_by_field_name(field));
    for child in pattern.named_children(&mut pattern.walk()) {
        if !others.contains(&Some(child)) && !kind.starts_with("scoped") {
            add_bound(child, found);
        }
    }
}
