//! What one file has, before the types of its expressions are known.

use super::declared::{Overrides, TypeDeclaration};
use super::modules::{ModulePath, ModuleRead, ScopedImport};
use super::names::Written;
use archmonitor_plugin_api::{FunctionDeclaration, NameUse};

/// What one file has.
#[derive(Default)]
pub(super) struct FileFacts {
    pub(super) index: usize,
    pub(super) functions: Vec<FunctionRead>,
    pub(super) types: Vec<TypeDeclaration>,
    pub(super) fields: Vec<Field>,
    pub(super) uses: Vec<NamedUse>,
    /// The words that no syntax tree has.
    pub(super) words: Vec<NameUse>,
    /// An expression only refers to ones before it. The first is unknown.
    pub(super) expressions: Vec<Expression>,
    pub(super) module: ModuleRead,
    /// The modules inside of it that import something.
    pub(super) inner_modules: Vec<ModuleRead>,
    pub(super) imports: Vec<ScopedImport>,
    /// The modules that the names look for a function in.
    pub(super) paths: Vec<ModulePath>,
    /// The types around a place, from the outside in. An empty name is an unknown one.
    pub(super) contexts: Vec<Vec<String>>,
}

pub(super) struct FunctionRead {
    pub(super) declaration: FunctionDeclaration,
    pub(super) member_of: Option<String>,
    /// The module of a function outside of all types.
    pub(super) module: Vec<String>,
    pub(super) returns: Written,
    pub(super) is_extension: bool,
    pub(super) is_prototype: bool,
    pub(super) overrides: Overrides,
}

pub(super) struct Field {
    pub(super) owner: String,
    pub(super) name: String,
    pub(super) expression: usize,
}

pub(super) struct NamedUse {
    pub(super) name: NameUse,
    pub(super) text: String,
    pub(super) looks: Looks,
}

/// Where a name looks for its function.
#[derive(Clone, Copy)]
pub(super) enum Looks {
    /// In the type of this expression, or in this module.
    In(usize, Option<usize>),
    /// The same, but not in a type that this one wraps.
    Directly(usize, Option<usize>),
    /// Outside of all types.
    Free,
    /// The same, in this module.
    InModule(Option<usize>),
    /// Under this name in the import with this number.
    Imported(usize),
    /// In the types of this context.
    Around(usize),
    Anywhere,
    /// It is no use.
    Nowhere,
}

pub(super) enum Expression {
    Unknown,
    Outside,
    /// The type around it, in this context.
    This(usize),
    /// A name that is no local variable.
    Name {
        name: String,
        context: usize,
        at: usize,
    },
    /// A member of an expression, or of this module.
    Member(usize, String, Option<usize>),
    Call(usize),
    Of(Written, usize),
}
