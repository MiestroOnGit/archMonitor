//! Read one file into pending declarations.

use crate::methods::{EmbeddedType, Method, TypeKey, TypeShape};
use crate::packages::{package_id, Packages};
use crate::syntax::{field_text, line_of, named_children, parameter_count, result_count, TypeRef};
use archmonitor_plugin_api::{slash_path, LanguageId, SourceFile, TypeFact, TypeId, TypeKind};
use extract_common::node_text;
use std::collections::HashMap;
use std::path::PathBuf;
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) packages: Packages,
    /// The name in each package clause, which may differ from the directory.
    pub(crate) clauses: HashMap<String, String>,
    pub(crate) files: Vec<PendingFile>,
}

pub(crate) struct PendingFile {
    pub(crate) path: PathBuf,
    pub(crate) package: String,
    pub(crate) imports: Vec<Import>,
    pub(crate) types: Vec<(TypeFact, TypeShape)>,
    /// Methods declared outside their type, by receiver type name.
    pub(crate) methods: Vec<(String, Method)>,
}

pub(crate) struct Import {
    pub(crate) path: String,
    pub(crate) alias: Option<String>,
    pub(crate) line: u32,
}

impl PendingFile {
    pub(crate) fn key(&self, name: &str) -> TypeKey {
        (self.package.clone(), name.to_string())
    }
}

pub(crate) fn collect_file(file: &SourceFile, tree: &Tree, pending: &mut Pending) {
    let source = file.contents.as_str();
    let root = tree.root_node();
    let children = named_children(root);
    let clause = children
        .iter()
        .find(|child| child.kind() == "package_clause")
        .and_then(|child| child.named_child(0))
        .map(|name| node_text(name, source))
        .unwrap_or_default();
    let package = pending.packages.add_file(&file.relative_path, clause);
    pending
        .clauses
        .entry(package.clone())
        .or_insert_with(|| clause.to_string());

    let mut out = PendingFile {
        path: file.relative_path.clone(),
        package,
        imports: Vec::new(),
        types: Vec::new(),
        methods: Vec::new(),
    };
    for child in children {
        match child.kind() {
            "import_declaration" => collect_imports(child, source, &mut out.imports),
            "method_declaration" => out.methods.extend(declared_method(child, source)),
            _ => {}
        }
    }
    collect_types(root, source, clause, false, &mut out);
    pending.files.push(out);
}

fn collect_imports(node: Node<'_>, source: &str, out: &mut Vec<Import>) {
    if node.kind() != "import_spec" {
        for child in named_children(node) {
            collect_imports(child, source, out);
        }
        return;
    }
    let Some(path) = field_text(node, "path", source) else {
        return;
    };
    out.push(Import {
        path: path.trim_matches(['"', '`']).to_string(),
        alias: field_text(node, "name", source),
        line: line_of(node),
    });
}

fn collect_types(
    node: Node<'_>,
    source: &str,
    clause: &str,
    in_function: bool,
    out: &mut PendingFile,
) {
    if node.kind() == "type_spec" {
        if let Some(name) = field_text(node, "name", source) {
            let fact = type_fact(node, name, clause, in_function, out);
            out.types.push((fact, type_shape(node, source)));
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
            "type_elem" if item.named_child_count() == 1 => {
                let embedded = item.named_child(0).and_then(|ty| TypeRef::read(ty, source));
                shape.embedded.extend(embedded.map(EmbeddedType::Written));
            }
            _ => {}
        }
    }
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
    })
}

fn declared_method(node: Node<'_>, source: &str) -> Option<(String, Method)> {
    let receiver = node.child_by_field_name("receiver")?.named_child(0)?;
    let ty = TypeRef::read(receiver.child_by_field_name("type")?, source)?;
    Some((ty.name, method(node, source)?))
}
