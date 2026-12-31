//! Functions and their uses in JavaScript and TypeScript.

mod functions;
mod imports;
mod variables;

use crate::ts::{node_text, parse_source};
use crate::usage::{
    bound_in, last_named, module_of_file, Import, Named, Naming, OutsideTypes, Place, Traits,
    TypeDeclaration, UsageSyntax, Value, Variable, Written,
};
use archmonitor_plugin_api::{LanguageId, Site, SourceFile, SourceLinks};
use std::borrow::Cow;
use tree_sitter::{Language, Node, Tree};

const FUNCTIONS: &[&str] = &[
    "arrow_function",
    "function_expression",
    "generator_function",
];

/// The files of one of the languages.
pub struct EcmaUsage<'a> {
    pub links: Option<&'a dyn SourceLinks>,
    pub language: LanguageId,
    pub peers: &'static [&'static str],
    /// Whether a variable keeps the type of its first value.
    pub is_typed: bool,
    pub grammar: fn(&SourceFile) -> Language,
    /// The script in a file, if there is something else in it. A byte keeps its place.
    pub script: fn(&SourceFile) -> Option<String>,
}

impl UsageSyntax for EcmaUsage<'_> {
    fn language(&self) -> LanguageId {
        self.language.clone()
    }

    fn traits(&self) -> Traits {
        Traits {
            has_named_packages: false,
            outside: OutsideTypes::None,
            rebinds_this: &[
                "function_declaration",
                "function_expression",
                "generator_function",
                "generator_function_declaration",
                "object",
            ],
            peers: self.peers,
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let source = match (self.script)(file) {
            Some(script) => Cow::Owned(script),
            None => Cow::Borrowed(file.contents.as_str()),
        };
        let tree = parse_source((self.grammar)(file), &source).ok()?;
        Some((source, tree))
    }

    fn module(&self, file: &SourceFile, _root: Node<'_>) -> Vec<String> {
        module_of_file(file, &["index"])
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        imports::imports(place)
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        functions::function(place)
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let text = |field| {
            let name = node.child_by_field_name(field)?;
            Some(node_text(name, place.source))
        };
        let found = match node.kind() {
            "class" | "class_declaration" | "abstract_class_declaration" => {
                let supertypes = named_children(node).into_iter();
                let supertypes = supertypes.filter(|it| it.kind() == "class_heritage");
                let supertypes = supertypes.flat_map(|it| self.supertypes(it, place.source));
                text("name").map(|name| TypeDeclaration::class(name, supertypes.collect()))
            }
            "enum_declaration" => text("name").map(|name| TypeDeclaration::class(name, Vec::new())),
            "interface_declaration" => {
                let supertypes = named_children(node).into_iter();
                let supertypes = supertypes.filter(|it| it.kind() == "extends_type_clause");
                let supertypes = supertypes.flat_map(|it| self.supertypes(it, place.source));
                text("name").map(|name| TypeDeclaration::open(name, supertypes.collect()))
            }
            "type_alias_declaration" | "type_parameter" => text("name").map(TypeDeclaration::alias),
            "import_specifier" => text("alias").map(TypeDeclaration::alias),
            _ => None,
        };
        found.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        variables::variables(place, self.is_typed)
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let Some(parent) = place.parent() else {
            return Naming::Nothing;
        };
        let has_alias = parent.child_by_field_name("alias").is_some();
        match (place.node.kind(), parent.kind()) {
            ("identifier", "import_specifier")
                if has_alias && self.indexed_alias(parent, place) =>
            {
                Naming::Mention
            }
            ("identifier", "import_specifier" | "export_specifier") if has_alias => {
                if place.is_field("name") {
                    Naming::Renamed
                } else {
                    Naming::Nothing
                }
            }
            (
                "identifier",
                "export_specifier" | "import_clause" | "import_specifier" | "namespace_import",
            ) => Naming::Mention,
            ("identifier", "class_declaration" | "class") => Naming::Nothing,
            ("identifier", _) => Naming::Free,
            ("property_identifier" | "private_property_identifier", "member_expression") => {
                let object = parent.child_by_field_name("object");
                object.map_or(Naming::Any, Naming::Member)
            }
            ("shorthand_property_identifier", _) if is_exported(place) => Naming::Mention,
            ("shorthand_property_identifier", _) => Naming::Free,
            ("shorthand_property_identifier_pattern", _) => Naming::Any,
            // `{ total: sum } = cart`
            ("property_identifier", "pair_pattern") => Naming::Any,
            _ => Naming::Nothing,
        }
    }

    fn value<'t>(&self, expression: Node<'t>, _source: &str) -> Value<'t> {
        let field = |name| expression.child_by_field_name(name);
        let found = match expression.kind() {
            "this" => Some(Value::This),
            "identifier" | "type_identifier" => Some(Value::Name(expression)),
            "member_expression" => field("object")
                .zip(field("property"))
                .map(|(object, name)| Value::Member(object, name)),
            "call_expression" => field("function").map(Value::Call),
            "new_expression" => field("constructor").map(Value::Of),
            "as_expression" | "satisfies_expression" => last_named(expression).map(Value::Of),
            "type_assertion" => last_named(expression).map(Value::Same),
            "assignment_expression" => field("right").map(Value::Same),
            "await_expression" | "non_null_expression" | "parenthesized_expression" => {
                expression.named_child(0).map(Value::Same)
            }
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        const THROUGH: &[&str] = &[
            "member_expression",
            "nested_type_identifier",
            "parenthesized_type",
            "type_annotation",
        ];
        let mut inner = ty;
        while matches!(inner.kind(), "type_annotation" | "parenthesized_type") {
            let Some(next) = inner.named_child(0) else {
                return Written::Unknown;
            };
            inner = next;
        }
        match inner.kind() {
            "this_type" | "this" => Written::Own,
            // `Cart | null`
            "union_type" => {
                let is_nothing =
                    |it: &Node<'_>| matches!(node_text(*it, source), "null" | "undefined");
                let mut parts = named_children(inner)
                    .into_iter()
                    .filter(|it| !is_nothing(it));
                match (parts.next(), parts.next()) {
                    (Some(only), None) => self.written(only, source),
                    _ => Written::Unknown,
                }
            }
            _ => Written::read(inner, source, THROUGH),
        }
    }

    fn is_block(&self, kind: &str) -> bool {
        FUNCTIONS.contains(&kind)
            // The names in a type of a function are only for the reader.
            || kind.ends_with("_signature")
            || matches!(
                kind,
                "catch_clause"
                    | "class_body"
                    | "constructor_type"
                    | "for_in_statement"
                    | "for_statement"
                    | "function_declaration"
                    | "function_type"
                    | "generator_function_declaration"
                    | "method_definition"
                    | "statement_block"
                    | "switch_body"
            )
    }
}

impl EcmaUsage<'_> {
    /// A rename does not call the function. Keep the conservative source
    /// decision if the index could have missed a use of the new name.
    fn indexed_alias(&self, import: Node<'_>, place: &Place<'_, '_>) -> bool {
        let Some(links) = self.links else {
            return false;
        };
        let Some(name) = import.child_by_field_name("name") else {
            return false;
        };
        let Some(alias) = import.child_by_field_name("alias") else {
            return false;
        };
        let file = &place.file.relative_path;
        let Some(target) = links.definition(&Site::new(file, name.byte_range())) else {
            return false;
        };
        let local = Site::new(file, alias.byte_range());
        let Some(renamed) = links.project_definition(&local) else {
            return false;
        };
        if renamed != target {
            links.rejected(&local);
            return false;
        }
        let Some(root) = place.around.first() else {
            return false;
        };
        let text = node_text(alias, place.source);
        let source = &place.file.contents;
        source.match_indices(text).all(|(start, _)| {
            let span = start..start + text.len();
            if span == alias.byte_range() {
                return true;
            }
            // Keep the fallback for template code outside a component's script.
            if place.source.get(span.clone()) != Some(text) {
                return links.definition(&Site::new(file, span)).is_some();
            }
            let Some(node) = root.named_descendant_for_byte_range(span.start, span.end) else {
                return false;
            };
            if node.is_error() {
                return false;
            }
            node.byte_range() != span
                || !matches!(node.kind(), "identifier" | "shorthand_property_identifier")
                || shadowed(node, text, place.source)
                || links.definition(&Site::new(file, span)).is_some()
        })
    }

    /// The names behind `extends` and `implements`. An empty one stands for an expression.
    fn supertypes(&self, clause: Node<'_>, source: &str) -> Vec<String> {
        let mut found = Vec::new();
        for ty in named_children(clause) {
            match ty.kind() {
                "extends_clause" | "implements_clause" => {
                    found.extend(self.supertypes(ty, source));
                }
                "type_arguments" => {}
                _ => found.push(self.written(ty, source).name().unwrap_or_default()),
            }
        }
        found
    }
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

/// The name of a function, a method, or a field, which has another field name in
/// JavaScript.
fn name_of(node: Node<'_>) -> Option<Node<'_>> {
    let name = node.child_by_field_name("name");
    name.or_else(|| node.child_by_field_name("property"))
}

/// The function that is the value of a variable or a field.
fn function_value(node: Node<'_>) -> Option<Node<'_>> {
    let value = node.child_by_field_name("value")?;
    FUNCTIONS.contains(&value.kind()).then_some(value)
}

/// Whether the object around it is what a CommonJS module exports.
fn is_exported(place: &Place<'_, '_>) -> bool {
    let assignment = place.above(1);
    let assignment = assignment.filter(|it| it.kind() == "assignment_expression");
    let left = assignment.and_then(|it| it.child_by_field_name("left"));
    left.is_some_and(|left| matches!(node_text(left, place.source), "module.exports" | "exports"))
}

/// A function parameter or block-local binding hides the import. Check its
/// lexical scope even if the index has no entry for the binding itself.
fn shadowed(node: Node<'_>, name: &str, source: &str) -> bool {
    let binds = |binding: Node<'_>| {
        bound_in(binding)
            .iter()
            .any(|v| node_text(v.name, source) == name)
    };
    let mut parent = node.parent();
    while let Some(scope) = parent {
        let parameters = scope
            .child_by_field_name("parameters")
            .or_else(|| scope.child_by_field_name("parameter"));
        if parameters.is_some_and(binds) {
            return true;
        }
        if scope.kind() == "statement_block" {
            let mut cursor = scope.walk();
            let declarations = scope
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "lexical_declaration");
            let names = declarations
                .flat_map(named_children)
                .filter_map(|decl| decl.child_by_field_name("name"));
            if names.into_iter().any(binds) {
                return true;
            }
        }
        parent = scope.parent();
    }
    false
}
