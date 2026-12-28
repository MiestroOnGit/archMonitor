//! What a frontend tells about its language, so that the names in the code find their
//! functions.

use super::declared::{Named, TypeDeclaration, Variable};
use super::modules::{Import, ModuleRules};
use super::names::{Naming, Value, Written};
use crate::ts::{node_text, parse_source};
use archmonitor_plugin_api::{LanguageId, SourceFile};
use std::borrow::Cow;
use std::collections::HashSet;
use tree_sitter::{Language, Node, Tree};

/// The syntax of functions, types, and variables in one language.
///
/// It may leave out what it cannot tell. An unknown receiver makes a name a possible use of
/// every function that has it.
pub trait UsageSyntax: Sync {
    fn language(&self) -> LanguageId;

    fn traits(&self) -> Traits;

    /// The source in the form that the grammar reads, and its tree. A byte must keep its
    /// place.
    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)>;

    /// The function that this node declares.
    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>>;

    /// The types that this node declares or adds something to.
    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration>;

    /// The module of a file, by the names of the directories and packages on the way to it.
    /// What the code around a function names comes on top.
    fn module(&self, _file: &SourceFile, _root: Node<'_>) -> Vec<String> {
        Vec::new()
    }

    /// What this node imports.
    fn imports(&self, _place: &Place<'_, '_>) -> Vec<Import> {
        Vec::new()
    }

    /// The variables, parameters, and fields that this node itself declares.
    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>>;

    /// How this identifier looks for a function. The name in a declaration does not get
    /// here.
    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t>;

    /// The number of arguments if this identifier is what a call calls.
    fn arguments(&self, _place: &Place<'_, '_>) -> Option<usize> {
        None
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t>;

    fn written(&self, ty: Node<'_>, source: &str) -> Written;

    /// Whether variables in this node are not there outside of it.
    fn is_block(&self, kind: &str) -> bool;

    /// Which of these names of functions and types stand where no tree of a file shows them,
    /// as `VisitLoop` in the `Visit##kind` of a C macro.
    fn names_elsewhere(&self, _files: &[SourceFile], _names: &HashSet<&str>) -> HashSet<String> {
        HashSet::new()
    }

    /// The children of a node, each with whether only a test build compiles it.
    fn children<'t>(&self, node: Node<'t>, _source: &str) -> Vec<(Node<'t>, bool)> {
        let children = node.children(&mut node.walk()).collect::<Vec<_>>();
        children.into_iter().map(|child| (child, false)).collect()
    }
}

/// What holds for a whole language.
#[derive(Clone, Copy, Debug)]
pub struct Traits {
    /// What stands between a type and its function: `.` or `::`.
    pub separator: &'static str,
    /// Whether the package of a file is a part of the full names in it.
    pub has_named_packages: bool,
    pub outside: OutsideTypes,
    /// Whether a value such as `Box<Cart>` has the methods of a type inside it.
    pub has_wrappers: bool,
    /// Whether a plain name may stand for a field of the type around it.
    pub has_plain_fields: bool,
    /// Whether a call finds a function behind a variable with the same name.
    pub calls_past_variables: bool,
    /// Whether an import may give a file the members of a type without naming them.
    pub has_silent_imports: bool,
    /// The kinds of nodes in which `this` and plain names mean something that only a
    /// compiler knows.
    pub rebinds_this: &'static [&'static str],
    /// Languages whose types code in this one can use.
    pub peers: &'static [&'static str],
    pub modules: ModuleRules,
}

/// Which types that are not in the project surely have no function of the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideTypes {
    Any,
    /// Only these. A check may show that a value of another one has a type of the project.
    These(&'static [&'static str]),
    /// None, because a type implements an interface without naming it.
    None,
}

impl Default for Traits {
    fn default() -> Self {
        Self {
            separator: ".",
            has_named_packages: true,
            outside: OutsideTypes::Any,
            has_wrappers: false,
            has_plain_fields: false,
            calls_past_variables: false,
            has_silent_imports: false,
            rebinds_this: &[],
            peers: &[],
            modules: ModuleRules::default(),
        }
    }
}

/// A node, and the ones around it from the outside in.
pub struct Place<'t, 's> {
    pub node: Node<'t>,
    pub around: &'s [Node<'t>],
    pub source: &'s str,
    /// The file, with the source as it was before a change for the grammar.
    pub file: &'s SourceFile,
}

impl<'t, 's> Place<'t, 's> {
    pub fn text(&self) -> &'s str {
        node_text(self.node, self.source)
    }

    pub fn parent(&self) -> Option<Node<'t>> {
        self.around.last().copied()
    }

    /// The node that is this many levels further out than the parent.
    pub fn above(&self, levels: usize) -> Option<Node<'t>> {
        let at = self.around.len().checked_sub(levels + 1)?;
        Some(self.around[at])
    }

    pub fn parent_is(&self, kinds: &[&str]) -> bool {
        self.parent().is_some_and(|it| kinds.contains(&it.kind()))
    }

    /// Whether the parent has the node in this field.
    pub fn is_field(&self, name: &str) -> bool {
        let parent = self.parent();
        parent.is_some_and(|it| it.child_by_field_name(name) == Some(self.node))
    }

    /// The nearest node around it that is one of these.
    pub fn nearest(&self, kinds: &[&str]) -> Option<Node<'t>> {
        let mut around = self.around.iter().rev();
        around.find(|it| kinds.contains(&it.kind())).copied()
    }
}

/// The tree of a source that the grammar reads as it is.
pub fn parse_as_is(language: Language, file: &SourceFile) -> Option<(Cow<'_, str>, Tree)> {
    let tree = parse_source(language, &file.contents).ok()?;
    Some((Cow::Borrowed(file.contents.as_str()), tree))
}
