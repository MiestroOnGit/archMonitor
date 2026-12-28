//! Functions and their uses in C and C++.

mod elsewhere;
mod functions;
mod macros;
mod names;
mod types;

use super::readable::{readable_cpp_text, readable_text};
use crate::ts::parse_source;
use crate::usage::{
    Import, ModuleRules, Named, Naming, Place, PlainNames, Traits, TypeDeclaration, UsageSyntax,
    Value, Variable, Written,
};
use archmonitor_plugin_api::{LanguageId, SourceFile};
use std::borrow::Cow;
use std::collections::HashSet;
use tree_sitter::{Language, Node, Tree};

pub struct CUsage {
    pub grammar: Language,
}

pub struct CppUsage {
    pub grammar: Language,
}

impl UsageSyntax for CUsage {
    fn language(&self) -> LanguageId {
        LanguageId::c()
    }

    fn traits(&self) -> Traits {
        Traits {
            has_named_packages: false,
            peers: &["cpp"],
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let text = readable_text(&file.contents, &self.grammar);
        parsed(&self.grammar, file, text)
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        functions::function(place, false)
    }

    fn types(&self, _place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        Vec::new()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        types::variables(place)
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        match names::naming(place) {
            // A member of a struct is no function.
            Naming::Member(_) | Naming::Direct(_) => Naming::Nothing,
            Naming::Around => Naming::Free,
            naming => naming,
        }
    }

    fn arguments(&self, place: &Place<'_, '_>) -> Option<usize> {
        names::arguments(place)
    }

    fn value<'t>(&self, _expression: Node<'t>, _source: &str) -> Value<'t> {
        Value::Unknown
    }

    fn written(&self, _ty: Node<'_>, _source: &str) -> Written {
        Written::Unknown
    }

    fn is_block(&self, kind: &str) -> bool {
        types::is_block(kind)
    }

    fn names_elsewhere(&self, files: &[SourceFile], names: &HashSet<&str>) -> HashSet<String> {
        elsewhere::names_elsewhere(files, names)
    }
}

impl UsageSyntax for CppUsage {
    fn language(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn traits(&self) -> Traits {
        Traits {
            separator: "::",
            has_named_packages: false,
            has_wrappers: true,
            has_plain_fields: true,
            peers: &["c"],
            modules: ModuleRules {
                plain_names: PlainNames::Anywhere,
                // The rest may be an inline namespace.
                is_named: |module, path| module.windows(path.len()).any(|part| part == path),
                ..ModuleRules::default()
            },
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let text = readable_cpp_text(&file.contents, &self.grammar).0;
        parsed(&self.grammar, file, text)
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        names::imports(place)
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        functions::function(place, true)
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        types::types(place)
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        types::variables(place)
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        names::naming(place)
    }

    fn arguments(&self, place: &Place<'_, '_>) -> Option<usize> {
        names::arguments(place)
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t> {
        names::value(expression, source)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        types::written(ty, source)
    }

    fn is_block(&self, kind: &str) -> bool {
        types::is_block(kind)
    }

    fn names_elsewhere(&self, files: &[SourceFile], names: &HashSet<&str>) -> HashSet<String> {
        elsewhere::names_elsewhere(files, names)
    }
}

/// The tree of this text in place of the one of the file.
fn parsed<'a>(
    grammar: &Language,
    file: &'a SourceFile,
    text: Option<String>,
) -> Option<(Cow<'a, str>, Tree)> {
    let text = text.map_or(Cow::Borrowed(file.contents.as_str()), Cow::Owned);
    let tree = parse_source(grammar.clone(), &text).ok()?;
    Some((text, tree))
}

/// The named child of this kind.
fn child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let mut children = node.named_children(&mut cursor);
    children.find(|child| child.kind() == kind)
}

/// The declarator in a pointer, a reference, or an array of it.
fn inner_declarator(declarator: Node<'_>) -> Option<Node<'_>> {
    let inner = declarator.child_by_field_name("declarator");
    // Not each kind names the field.
    let is_plain = matches!(
        declarator.kind(),
        "attributed_declarator"
            | "parenthesized_declarator"
            | "reference_declarator"
            | "variadic_declarator"
    );
    inner.or_else(|| declarator.named_child(0).filter(|_| is_plain))
}
