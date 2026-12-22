use crate::index::TypeIndex;
use crate::names::resolve_type_name;
use crate::references::ReferenceScan;
use crate::syntax::{
    child_of_kind, declaration_name, is_type_declaration, line_of, named_children, package_name,
    type_node_name,
};
use crate::walker::ImplWalker;
use archmonitor_plugin_api::{ImplementationFact, LanguageFacts, SourceFile, TypeFact};
use extract_common::{language_from_fn, parse_source, JvmPeers};
use tree_sitter::Node;

pub(crate) fn resolve_implementations(
    files: &[SourceFile],
    kotlin: &JvmPeers,
    facts: &mut LanguageFacts,
) {
    let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
    let language = language_from_fn(language);
    let index_types = facts.types.clone();
    let index = TypeIndex::new(facts);
    for file in files {
        resolve_file_implementations(
            file,
            language.clone(),
            &index_types,
            (&index, kotlin),
            facts,
        );
    }
}

fn resolve_file_implementations(
    file: &SourceFile,
    language: tree_sitter::Language,
    index_types: &[TypeFact],
    (index, kotlin): (&TypeIndex, &JvmPeers),
    facts: &mut LanguageFacts,
) {
    let Ok(tree) = parse_source(language, &file.contents) else {
        return;
    };
    let source = file.contents.as_str();
    let package = package_name(tree.root_node(), source);
    let imports = crate::imports::file_imports(tree.root_node(), source);
    ReferenceScan {
        source,
        file: &file.relative_path,
        package: &package,
        index,
        kotlin,
    }
    .collect(tree.root_node(), facts);
    let mut walker = ImplWalker {
        source,
        file: &file.relative_path,
        package: &package,
        imports: &imports,
        types: index_types,
        stack: Vec::new(),
        facts,
    };
    walk_implementations(tree.root_node(), &mut walker);
}

fn walk_implementations(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    if is_type_declaration(node.kind()) {
        walk_named_type(node, walker);
        return;
    }

    if is_anonymous_host(node) && walk_anonymous_type(node, walker) {
        return;
    }

    walk_child_nodes(node, walker);
}

fn is_anonymous_host(node: Node<'_>) -> bool {
    node.kind() == "object_creation_expression" || node.kind() == "enum_constant"
}

fn walk_named_type(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    let Some(fact) = find_type_fact(walker, node) else {
        walk_child_nodes(node, walker);
        return;
    };
    emit_contracts(node, &fact, walker);
    walker.stack.push(fact);
    if let Some(body) = node.child_by_field_name("body") {
        walk_child_nodes(body, walker);
    }
    walker.stack.pop();
}

fn walk_anonymous_type(node: Node<'_>, walker: &mut ImplWalker<'_>) -> bool {
    let Some(fact) = find_anonymous_fact(walker, node) else {
        return false;
    };
    emit_anonymous_contracts(node, &fact, walker);
    walker.stack.push(fact);
    if let Some(body) = anonymous_body(node) {
        walk_child_nodes(body, walker);
    }
    walker.stack.pop();
    walk_anonymous_siblings(node, walker);
    true
}

fn anonymous_body(node: Node<'_>) -> Option<Node<'_>> {
    let children = named_children(node);
    children
        .into_iter()
        .find(|child| child.kind() == "class_body")
        .or_else(|| node.child_by_field_name("body"))
}

fn walk_anonymous_siblings(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    for child in named_children(node) {
        if child.kind() != "class_body" && child.kind() != "enum_constant" {
            walk_implementations(child, walker);
        }
    }
}

fn walk_child_nodes(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    for child in named_children(node) {
        walk_implementations(child, walker);
    }
}

fn find_type_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let name = declaration_name(node, walker.source)?;
    let line = line_of(node);
    walker
        .types
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line && ty.name == name)
        .cloned()
}

fn find_anonymous_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let line = line_of(node);
    let name = format!("$anon{line}");
    walker
        .types
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line && ty.name == name)
        .cloned()
}

fn emit_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if let Some(superclass) = node.child_by_field_name("superclass") {
        if let Some(name) = first_type_name(superclass, walker.source) {
            contracts.push((name, line_of(superclass)));
        }
    }
    if let Some(interfaces) = node.child_by_field_name("interfaces") {
        collect_type_list_names(interfaces, walker.source, &mut contracts);
    }
    if let Some(extends) = child_of_kind(node, "extends_interfaces") {
        collect_type_list_names(extends, walker.source, &mut contracts);
    }
    record_resolved_contracts(implementor, contracts, walker);
}

fn emit_anonymous_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if node.kind() == "object_creation_expression" {
        push_created_type_contract(node, walker.source, &mut contracts);
    } else if node.kind() == "enum_constant" {
        push_enum_parent_contract(node, walker, &mut contracts);
    }
    record_resolved_contracts(implementor, contracts, walker);
}

fn push_created_type_contract(node: Node<'_>, source: &str, contracts: &mut Vec<(String, u32)>) {
    if let Some(ty) = node.child_by_field_name("type") {
        if let Some(name) = type_node_name(ty, source) {
            contracts.push((name, line_of(ty)));
        }
    }
}

fn push_enum_parent_contract(
    node: Node<'_>,
    walker: &ImplWalker<'_>,
    contracts: &mut Vec<(String, u32)>,
) {
    if let Some(parent) = walker.stack.last() {
        contracts.push((parent.qualified_name.clone(), line_of(node)));
    }
}

fn record_resolved_contracts(
    implementor: &TypeFact,
    contracts: Vec<(String, u32)>,
    walker: &mut ImplWalker<'_>,
) {
    for (raw, line) in contracts {
        if raw == "java.lang.Object" || raw == "Object" || raw == implementor.qualified_name {
            continue;
        }
        push_resolved_contract(implementor, &raw, line, walker);
    }
}

fn push_resolved_contract(
    implementor: &TypeFact,
    raw: &str,
    line: u32,
    walker: &mut ImplWalker<'_>,
) {
    if let Some(contract) = resolve_type_name(raw, implementor, walker) {
        if contract.id == implementor.id {
            return;
        }
        walker.facts.implementations.push(ImplementationFact {
            implementor: implementor.id.clone(),
            contract: contract.id,
            file: walker.file.to_path_buf(),
            line,
        });
    }
}

fn first_type_name(node: Node<'_>, source: &str) -> Option<String> {
    named_children(node)
        .into_iter()
        .find_map(|child| type_node_name(child, source))
        .or_else(|| type_node_name(node, source))
}

fn collect_type_list_names(node: Node<'_>, source: &str, out: &mut Vec<(String, u32)>) {
    if let Some(name) = type_node_name(node, source) {
        if !is_type_list_container(node.kind()) {
            out.push((name, line_of(node)));
            return;
        }
    }
    for child in named_children(node) {
        collect_type_list_names(child, source, out);
    }
}

fn is_type_list_container(kind: &str) -> bool {
    matches!(
        kind,
        "super_interfaces" | "extends_interfaces" | "type_list" | "superclass"
    )
}
