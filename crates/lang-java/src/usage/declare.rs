//! The types and methods that one Java file declares, with names as they are written.

use super::types::{parameters, type_parameters, with_dimensions, written_type};
use crate::imports::import_target;
use crate::syntax::{
    annotation_names, children, declaration_name, has_modifier, is_type_declaration,
    named_children, package_name, qualify, simple_annotation_name,
};
use extract_common::node_text;
use extract_common::usage::Overrides;
use std::ops::Range;
use tree_sitter::Node;

/// What one file declares.
#[derive(Debug, Default)]
pub(super) struct Unit {
    /// Index of the file.
    pub(super) file: usize,
    pub(super) package: String,
    pub(super) imports: Vec<Import>,
    pub(super) types: Vec<DeclaredType>,
}

#[derive(Debug)]
pub(super) struct Import {
    /// Without the `.*`.
    pub(super) name: String,
    pub(super) is_static: bool,
    pub(super) is_wildcard: bool,
}

#[derive(Debug, Default)]
pub(super) struct DeclaredType {
    /// The first byte of its node, which tells it apart in its file.
    pub(super) start: usize,
    /// Empty for an anonymous class.
    pub(super) name: String,
    pub(super) qualified_name: String,
    /// Index in the unit of the type around it.
    pub(super) outer: Option<usize>,
    /// Whether code finds it by its name in the outer type.
    pub(super) is_member: bool,
    pub(super) supers: Vec<String>,
    pub(super) type_parameters: Vec<String>,
    pub(super) fields: Vec<(String, String)>,
    /// Methods that the compiler adds.
    pub(super) given: Vec<String>,
    pub(super) methods: Vec<DeclaredMethod>,
}

#[derive(Debug)]
pub(super) struct DeclaredMethod {
    pub(super) name: String,
    pub(super) name_start: usize,
    pub(super) range: Range<usize>,
    pub(super) parameters: Vec<String>,
    pub(super) is_variadic: bool,
    pub(super) returns: String,
    pub(super) type_parameters: Vec<String>,
    pub(super) is_entry_point: bool,
    pub(super) overrides: Overrides,
}

/// Annotations that say something to the compiler or to people. Any other one may be
/// there for a framework that calls the method.
const PLAIN_ANNOTATIONS: &[&str] = &[
    "CheckForNull",
    "CheckReturnValue",
    "Contract",
    "Deprecated",
    "FunctionalInterface",
    "Immutable",
    "NonNull",
    "Nonnull",
    "NotNull",
    "Nullable",
    "Override",
    "SafeVarargs",
    "SuppressFBWarnings",
    "SuppressWarnings",
    "ThreadSafe",
    "VisibleForTesting",
];

/// Methods that serialization and the garbage collector find by name.
const CALLED_BY_RUNTIME: &[&str] = &[
    "finalize",
    "readExternal",
    "readObject",
    "readObjectNoData",
    "readResolve",
    "writeExternal",
    "writeObject",
    "writeReplace",
];

/// What each enum has.
const ENUM_METHODS: &[&str] = &[
    "compareTo",
    "getDeclaringClass",
    "name",
    "ordinal",
    "valueOf",
    "values",
];

pub(super) fn read_declarations(file: usize, source: &str, root: Node<'_>) -> Unit {
    let mut reader = Reader {
        source,
        // Without one of these in the file, a method that overrides another does not say so.
        marks_overrides: source.contains("@Override"),
        unit: Unit {
            file,
            package: package_name(root, source),
            imports: imports(root, source),
            types: Vec::new(),
        },
    };
    reader.visit(root, None);
    reader.unit
}

fn imports(root: Node<'_>, source: &str) -> Vec<Import> {
    let declarations = named_children(root).into_iter();
    let declarations = declarations.filter(|it| it.kind() == "import_declaration");
    declarations
        .filter_map(|declaration| {
            let name = import_target(declaration, source)?;
            let is_static = |it: &Node<'_>| node_text(*it, source) == "static";
            Some(Import {
                is_wildcard: name.ends_with(".*"),
                name: name.trim_end_matches(".*").to_string(),
                is_static: children(declaration).iter().any(is_static),
            })
        })
        .collect()
}

struct Reader<'a> {
    source: &'a str,
    marks_overrides: bool,
    unit: Unit,
}

impl Reader<'_> {
    /// Read the types below a node, also those in bodies of methods. `outer` is the type
    /// around it.
    fn visit(&mut self, node: Node<'_>, outer: Option<usize>) {
        let outer = if is_type_declaration(node.kind()) || is_anonymous_class(node) {
            self.read_type(node, outer).or(outer)
        } else {
            outer
        };
        for child in named_children(node) {
            self.visit(child, outer);
        }
    }

    fn read_type(&mut self, node: Node<'_>, outer: Option<usize>) -> Option<usize> {
        let is_anonymous = !is_type_declaration(node.kind());
        let name = if is_anonymous {
            String::new()
        } else {
            declaration_name(node, self.source)?.to_string()
        };
        let shown = if is_anonymous { "<anonymous>" } else { &name };
        let qualified_name = match outer {
            Some(outer) => format!("{}.{shown}", self.unit.types[outer].qualified_name),
            None => qualify(&self.unit.package, shown),
        };
        let mut ty = DeclaredType {
            start: node.start_byte(),
            qualified_name,
            outer,
            is_member: !is_anonymous && is_member(node),
            supers: self.supers(node),
            type_parameters: type_parameters(node, self.source),
            name,
            ..DeclaredType::default()
        };
        if let Some(components) = node.child_by_field_name("parameters") {
            let components = parameters(components, self.source).into_iter();
            ty.fields.extend(components.map(|it| (it.name, it.ty)));
            ty.given = ty.fields.iter().map(|(name, _)| name.clone()).collect();
        }
        if node.kind() == "enum_declaration" {
            ty.given = ENUM_METHODS.iter().map(|name| name.to_string()).collect();
        }
        if let Some(body) = body_of(node) {
            self.read_members(body, &mut ty);
        }
        self.unit.types.push(ty);
        Some(self.unit.types.len() - 1)
    }

    /// The written supertypes. An anonymous class has the type behind `new`.
    fn supers(&self, node: Node<'_>) -> Vec<String> {
        if let Some(ty) = node.child_by_field_name("type") {
            return vec![written_type(ty, self.source)];
        }
        let mut supers = Vec::new();
        let clauses = children(node).into_iter().filter(|child| {
            matches!(
                child.kind(),
                "superclass" | "super_interfaces" | "extends_interfaces"
            )
        });
        for part in clauses.flat_map(named_children) {
            let types = if part.kind() == "type_list" {
                named_children(part)
            } else {
                vec![part]
            };
            supers.extend(types.into_iter().map(|ty| written_type(ty, self.source)));
        }
        supers
    }

    fn read_members(&self, body: Node<'_>, ty: &mut DeclaredType) {
        // A framework may fill or write such a type through its accessors.
        let is_annotated = body.parent().is_some_and(|ty| self.has_annotation(ty));
        for member in named_children(body) {
            match member.kind() {
                "enum_body_declarations" => self.read_members(member, ty),
                "enum_constant" => {
                    let name = member.child_by_field_name("name");
                    let name = name.map(|name| node_text(name, self.source).to_string());
                    ty.fields
                        .extend(name.map(|name| (name, ty.qualified_name.clone())));
                }
                "field_declaration" | "constant_declaration" => {
                    ty.fields.extend(declared_variables(member, self.source));
                }
                "method_declaration" => {
                    let method = self.read_method(member);
                    ty.methods.extend(method.map(|method| DeclaredMethod {
                        is_entry_point: method.is_entry_point
                            || is_annotated && is_accessor(&method.name),
                        ..method
                    }));
                }
                _ => {}
            }
        }
    }

    fn read_method(&self, node: Node<'_>) -> Option<DeclaredMethod> {
        let name = node.child_by_field_name("name")?;
        let list = node.child_by_field_name("parameters")?;
        let parameters = parameters(list, self.source);
        Some(DeclaredMethod {
            name: node_text(name, self.source).to_string(),
            name_start: name.start_byte(),
            range: node.byte_range(),
            is_variadic: parameters.last().is_some_and(|it| it.is_variadic),
            parameters: parameters.into_iter().map(|it| it.ty).collect(),
            returns: with_dimensions(node.child_by_field_name("type")?, node, self.source),
            type_parameters: type_parameters(node, self.source),
            is_entry_point: self.is_entry_point(node, node_text(name, self.source)),
            overrides: self.overrides(node),
        })
    }

    fn overrides(&self, method: Node<'_>) -> Overrides {
        let annotations = annotation_names(method, self.source);
        if annotations.iter().any(|name| name == "Override") {
            Overrides::Yes
        } else if self.marks_overrides || has_modifier(method, self.source, "private") {
            Overrides::No
        } else {
            Overrides::Unknown
        }
    }

    /// Whether something but the compiler reads an annotation of the declaration.
    fn has_annotation(&self, declaration: Node<'_>) -> bool {
        let annotations = annotation_names(declaration, self.source);
        let mut annotations = annotations.iter().map(|name| simple_annotation_name(name));
        annotations.any(|name| !PLAIN_ANNOTATIONS.contains(&name))
    }

    fn is_entry_point(&self, method: Node<'_>, name: &str) -> bool {
        self.has_annotation(method)
            || name == "main" && has_modifier(method, self.source, "static")
            || CALLED_BY_RUNTIME.contains(&name)
    }
}

fn is_accessor(name: &str) -> bool {
    let is_upper = |rest: &str| rest.starts_with(char::is_uppercase);
    let mut kinds = ["get", "set", "is"].iter();
    kinds.any(|kind| name.strip_prefix(kind).is_some_and(is_upper))
}

/// The variables of a field or local declaration, with their written types.
pub(super) fn declared_variables(node: Node<'_>, source: &str) -> Vec<(String, String)> {
    let Some(ty) = node.child_by_field_name("type") else {
        return Vec::new();
    };
    let mut cursor = node.walk();
    let variables = node.children_by_field_name("declarator", &mut cursor);
    let variables = variables.filter_map(|variable| {
        let name = variable.child_by_field_name("name")?;
        let ty = with_dimensions(ty, variable, source);
        Some((node_text(name, source).to_string(), ty))
    });
    variables.collect()
}

pub(super) fn is_anonymous_class(node: Node<'_>) -> bool {
    node.kind() == "object_creation_expression" && body_of(node).is_some()
}

pub(super) fn body_of(node: Node<'_>) -> Option<Node<'_>> {
    let mut named = named_children(node).into_iter();
    let body = node.child_by_field_name("body");
    body.or_else(|| named.find(|child| child.kind() == "class_body"))
}

/// Whether a type stands right in the file or in the body of a type, and not in a method.
fn is_member(node: Node<'_>) -> bool {
    let around = node.parent().map_or("", |parent| parent.kind());
    around == "program" || around.ends_with("_body") || around == "enum_body_declarations"
}
