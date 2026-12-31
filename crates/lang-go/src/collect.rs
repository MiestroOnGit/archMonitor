//! Read one file into pending declarations.

use crate::methods::{EmbeddedType, Method, TypeKey, TypeShape};
use crate::packages::{package_id, Packages};
use crate::syntax::{
    field_text, line_of, named_children, names_declared, parameter_count, result_count,
    result_types, TypeRef,
};
use archmonitor_plugin_api::{
    slash_path, InjectionFact, InjectionSite, LanguageId, Site, SourceFile, TypeFact, TypeId,
    TypeKind,
};
use extract_common::node_text;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tree_sitter::{Node, Tree};

/// Values that carry data or control, not collaborators.
pub(crate) const PLAIN_TYPES: &[&str] = &[
    "any",
    "bool",
    "byte",
    "comparable",
    "complex64",
    "complex128",
    "error",
    "float32",
    "float64",
    "int",
    "int8",
    "int16",
    "int32",
    "int64",
    "rune",
    "string",
    "uint",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "uintptr",
    "context.Context",
    "time.Duration",
    "time.Time",
];

#[derive(Default)]
pub(crate) struct Pending {
    /// The package that each directory holds.
    pub(crate) dir_clauses: HashMap<PathBuf, String>,
    pub(crate) packages: Packages,
    /// The name in each package clause, which may differ from the directory.
    pub(crate) clauses: HashMap<String, String>,
    pub(crate) files: Vec<PendingFile>,
}

pub(crate) struct PendingFile {
    pub(crate) clause: Option<Site>,
    pub(crate) path: PathBuf,
    pub(crate) package: String,
    pub(crate) imports: Vec<Import>,
    pub(crate) types: Vec<Declaration>,
    /// Methods declared outside their type, by receiver type name.
    pub(crate) methods: Vec<(String, Method)>,
    pub(crate) constructors: Vec<Constructor>,
    pub(crate) assertions: Vec<Assertion>,
}

/// `var _ Reader = (*File)(nil)` makes the compiler check that `File` is a
/// `Reader`.
pub(crate) struct Assertion {
    pub(crate) interface: TypeRef,
    pub(crate) implementor: TypeRef,
}

pub(crate) struct Declaration {
    pub(crate) fact: TypeFact,
    pub(crate) site: Site,
    pub(crate) shape: TypeShape,
    /// Types such as `type Level int`, which Go uses for enums.
    pub(crate) is_data: bool,
}

pub(crate) struct Import {
    pub(crate) site: Site,
    pub(crate) target: Option<String>,
    pub(crate) path: String,
    pub(crate) alias: Option<String>,
    pub(crate) line: u32,
}

/// A `New…` function and the type it builds.
pub(crate) struct Constructor {
    pub(crate) type_name: String,
    pub(crate) collaborators: Vec<(String, Option<Site>)>,
    pub(crate) line: u32,
}

impl Constructor {
    pub(crate) fn into_fact(
        self,
        type_id: TypeId,
        file: PathBuf,
    ) -> (InjectionFact, Vec<Option<Site>>) {
        let (collaborators, sites): (Vec<_>, _) = self.collaborators.into_iter().unzip();
        let fact = InjectionFact {
            type_id,
            site: InjectionSite::Constructor,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file,
            line: self.line,
        };
        (fact, sites)
    }
}

impl PendingFile {
    pub(crate) fn key(&self, name: &str) -> TypeKey {
        (self.package.clone(), name.to_string())
    }

    /// The import path that the file refers to as `name`, read as a library
    /// goes: by the last part of its path, unless the import renames it.
    pub(crate) fn library(&self, name: &str) -> Option<&str> {
        self.imports.iter().find_map(|import| {
            let last = import.path.rsplit('/').next();
            let local = import.alias.as_deref().or(last)?;
            (local == name).then_some(import.path.as_str())
        })
    }
}

pub(crate) fn collect_file(file: &SourceFile, tree: &Tree, pending: &mut Pending) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let children = named_children(root);
    let token = children
        .iter()
        .find(|child| child.kind() == "package_clause")
        .and_then(|child| child.named_child(0));
    let clause = token
        .map(|name| node_text(name, source))
        .unwrap_or_default();
    let dir = file.relative_path.parent().unwrap_or(Path::new(""));
    let dir_clause = pending.dir_clauses.get(dir).map_or(clause, String::as_str);
    let package = pending
        .packages
        .add_file(&file.relative_path, clause, dir_clause);
    pending
        .clauses
        .entry(package.clone())
        .or_insert_with(|| clause.to_string());

    let mut out = PendingFile {
        clause: token.map(|name| Site::new(&file.relative_path, name.byte_range())),
        path: file.relative_path.clone(),
        package,
        imports: Vec::new(),
        types: Vec::new(),
        methods: Vec::new(),
        constructors: Vec::new(),
        assertions: Vec::new(),
    };
    for child in children {
        match child.kind() {
            "import_declaration" => collect_imports(child, source, &mut out),
            "method_declaration" => out.methods.extend(declared_method(child, source)),
            "var_declaration" => collect_assertions(child, source, &mut out.assertions),
            "function_declaration" => out
                .constructors
                .extend(constructor(child, source, &out.path)),
            _ => {}
        }
    }
    collect_types(root, source, clause, false, &mut out);
    pending.files.push(out);
}

fn collect_imports(node: Node<'_>, source: &str, out: &mut PendingFile) {
    if node.kind() != "import_spec" {
        for child in named_children(node) {
            collect_imports(child, source, out);
        }
        return;
    }
    let Some(token) = node.child_by_field_name("path") else {
        return;
    };
    let path = node_text(token, source);
    out.imports.push(Import {
        target: None,
        site: Site::new(
            &out.path,
            token.start_byte() + 1..token.end_byte().saturating_sub(1),
        ),
        path: path.trim_matches(['"', '`']).to_string(),
        alias: field_text(node, "name", source),
        line: line_of(node),
    });
}

fn collect_assertions(node: Node<'_>, source: &str, out: &mut Vec<Assertion>) {
    if node.kind() != "var_spec" {
        for child in named_children(node) {
            collect_assertions(child, source, out);
        }
        return;
    }
    if field_text(node, "name", source).as_deref() != Some("_") {
        return;
    }
    let interface = node.child_by_field_name("type");
    out.extend(
        interface
            .and_then(|ty| TypeRef::read(ty, source))
            .zip(field_text(node, "value", source).and_then(|value| asserted_type(&value)))
            .map(|(interface, implementor)| Assertion {
                interface,
                implementor,
            }),
    );
}

/// The type in `(*T)(nil)`, `&T{}`, `T{}`, `new(T)`, or `T(value)`.
fn asserted_type(value: &str) -> Option<TypeRef> {
    let name = value.strip_prefix("new(").unwrap_or(value);
    let name = name.trim_start_matches(['(', '*', '&', ' ']);
    let is_name = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '.';
    let name = name.split(|ch| !is_name(ch)).next()?;
    let (qualifier, name) = match name.rsplit_once('.') {
        Some((qualifier, name)) => (Some(qualifier.to_string()), name),
        None => (None, name),
    };
    (!name.is_empty()).then(|| TypeRef {
        qualifier,
        name: name.to_string(),
    })
}

fn collect_types(
    node: Node<'_>,
    source: &str,
    clause: &str,
    in_function: bool,
    out: &mut PendingFile,
) {
    if node.kind() == "type_spec" {
        if let Some(token) = node.child_by_field_name("name") {
            let name = node_text(token, source).to_string();
            let ty = node.child_by_field_name("type");
            out.types.push(Declaration {
                fact: type_fact(node, name, clause, in_function, out),
                site: Site::new(&out.path, token.byte_range()),
                shape: type_shape(node, source),
                is_data: ty.is_some_and(|ty| is_plain(ty, source)),
            });
        }
    }
    let in_function = in_function || node.kind() == "block";
    for child in named_children(node) {
        collect_types(child, source, clause, in_function, out);
    }
}

fn type_fact(
    node: Node<'_>,
    name: String,
    clause: &str,
    in_function: bool,
    out: &PendingFile,
) -> TypeFact {
    let language = LanguageId::go();
    let line = line_of(node);
    let qualified_name = format!("{clause}.{name}");
    let is_interface = node
        .child_by_field_name("type")
        .is_some_and(|ty| ty.kind() == "interface_type");
    TypeFact {
        id: TypeId::new(&language, &slash_path(&out.path), &qualified_name, line),
        name,
        qualified_name,
        package_id: package_id(&out.package),
        file: out.path.clone(),
        line,
        kind: if is_interface {
            TypeKind::Interface
        } else {
            TypeKind::Struct
        },
        parent_type: None,
        // Set once the whole method set is known.
        is_contract: false,
        is_concrete: !is_interface,
        is_nested: in_function,
        nested_in_function: in_function,
        is_static_nested: false,
    }
}

fn type_shape(spec: Node<'_>, source: &str) -> TypeShape {
    let mut shape = TypeShape::default();
    let Some(body) = spec.child_by_field_name("type") else {
        return shape;
    };
    match body.kind() {
        "interface_type" => read_interface(body, source, &mut shape),
        "struct_type" => read_embedded_fields(body, source, &mut shape),
        _ => {}
    }
    shape
}

fn read_interface(body: Node<'_>, source: &str, shape: &mut TypeShape) {
    for item in named_children(body) {
        match item.kind() {
            "method_elem" => shape.methods.extend(method(item, source)),
            // `Reader` embeds an interface. `~int | string` is a constraint.
            "type_elem" if is_type_set(item) => shape.has_type_set = true,
            "type_elem" => {
                let embedded = item.named_child(0).and_then(|ty| TypeRef::read(ty, source));
                shape.embedded.extend(embedded.map(EmbeddedType::Written));
            }
            _ => {}
        }
    }
}

fn is_type_set(element: Node<'_>) -> bool {
    let terms = named_children(element);
    terms.len() > 1 || terms.iter().any(|term| term.kind() == "negated_type")
}

fn read_embedded_fields(body: Node<'_>, source: &str, shape: &mut TypeShape) {
    let fields = named_children(body).into_iter().flat_map(named_children);
    let embedded = fields
        .filter(|field| field.kind() == "field_declaration")
        .filter(|field| field.child_by_field_name("name").is_none())
        .filter_map(|field| field.child_by_field_name("type"))
        .filter_map(|ty| TypeRef::read(ty, source));
    shape.embedded.extend(embedded.map(EmbeddedType::Written));
}

fn method(node: Node<'_>, source: &str) -> Option<Method> {
    Some(Method {
        name: field_text(node, "name", source)?,
        parameters: parameter_count(node.child_by_field_name("parameters")?),
        results: result_count(node),
        declared_in: None,
    })
}

fn declared_method(node: Node<'_>, source: &str) -> Option<(String, Method)> {
    let receiver = node.child_by_field_name("receiver")?.named_child(0)?;
    let ty = TypeRef::read(receiver.child_by_field_name("type")?, source)?;
    Some((ty.name, method(node, source)?))
}

fn constructor(node: Node<'_>, source: &str, file: &Path) -> Option<Constructor> {
    let name = field_text(node, "name", source)?;
    let rest = name.strip_prefix("New")?;
    if rest.starts_with(char::is_lowercase) {
        return None;
    }
    let built = TypeRef::read(*result_types(node).first()?, source)?;
    if built.qualifier.is_some() {
        return None;
    }
    let parameters = named_children(node.child_by_field_name("parameters")?);
    Some(Constructor {
        type_name: built.name,
        collaborators: parameters
            .into_iter()
            .flat_map(|parameter| collaborators(parameter, source, file))
            .collect(),
        line: line_of(node),
    })
}

fn is_plain(ty: Node<'_>, source: &str) -> bool {
    TypeRef::read(ty, source).is_some_and(|ty| PLAIN_TYPES.contains(&ty.label().as_str()))
}

/// `opts ...Option` configures the value, so it is not a collaborator.
fn collaborators(parameter: Node<'_>, source: &str, file: &Path) -> Vec<(String, Option<Site>)> {
    if parameter.kind() != "parameter_declaration" {
        return Vec::new();
    }
    let ty = parameter.child_by_field_name("type");
    let Some((ty, token)) = ty.and_then(|ty| TypeRef::with_node(ty, source)) else {
        return Vec::new();
    };
    let label = ty.label();
    let site = (node_text(token, source) == label).then(|| Site::new(file, token.byte_range()));
    vec![(label, site); names_declared(parameter)]
}
