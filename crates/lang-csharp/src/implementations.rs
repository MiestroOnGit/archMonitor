use crate::imports::{file_usings, UsingDirective};
use crate::index::TypeIndex;
use crate::names::resolve_type_name;
use crate::partials::canonical_type;
use crate::references::ReferenceScan;
use crate::syntax::{
    declaration_name, is_skipped_base, is_type_declaration, line_of, named_children, type_node_name,
};
use crate::values::ValueNames;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::{ImplementationFact, LanguageFacts, SourceFile, TypeFact};
use extract_common::{language_from_fn, parse_source};
use tree_sitter::Node;

pub(crate) fn resolve_implementations(
    files: &[SourceFile],
    facts: &mut LanguageFacts,
    originals: &[TypeFact],
    global_usings: &[UsingDirective],
) {
    let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
    let language = language_from_fn(language);
    let index_types = facts.types.clone();
    let index = TypeIndex::new(facts);
    let values = ValueNames::new(files, originals);
    for file in files {
        resolve_file_implementations(
            file,
            language.clone(),
            &index_types,
            (&index, &values),
            originals,
            global_usings,
            facts,
        );
    }
}

fn resolve_file_implementations(
    file: &SourceFile,
    language: tree_sitter::Language,
    index_types: &[TypeFact],
    (index, values): (&TypeIndex, &ValueNames<'_>),
    originals: &[TypeFact],
    global_usings: &[UsingDirective],
    facts: &mut LanguageFacts,
) {
    let Ok(tree) = parse_source(language, &file.contents) else {
        return;
    };
    let source = file.contents.as_str();
    let mut usings = file_usings(tree.root_node(), source);
    for item in global_usings {
        if !usings
            .iter()
            .any(|existing| existing.target == item.target && existing.alias == item.alias)
        {
            usings.push(item.clone());
        }
    }
    ReferenceScan {
        source,
        file: &file.relative_path,
        index,
        values,
    }
    .collect(tree.root_node(), facts);
    let mut walker = ImplWalker {
        source,
        file: &file.relative_path,
        package: String::new(),
        usings: &usings,
        types: index_types,
        originals,
        stack: Vec::new(),
        facts,
    };
    walk_compilation_unit(tree.root_node(), &mut walker);
}

fn walk_compilation_unit(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    let mut namespace = String::new();
    for child in named_children(node) {
        if child.kind() == "file_scoped_namespace_declaration" {
            namespace = crate::syntax::namespace_name(child, walker.source);
            walk_namespace(child, walker, &namespace);
            continue;
        }
        walk_implementations(child, walker, &namespace);
    }
}

fn walk_implementations(node: Node<'_>, walker: &mut ImplWalker<'_>, namespace: &str) {
    walker.package = namespace.to_string();
    if node.kind() == "namespace_declaration" || node.kind() == "file_scoped_namespace_declaration"
    {
        let name = crate::syntax::namespace_name(node, walker.source);
        let nested = join_namespace(namespace, &name);
        walk_namespace(node, walker, &nested);
        return;
    }

    if is_type_declaration(node.kind()) {
        walk_named_type(node, walker, namespace);
        return;
    }

    walk_child_nodes(node, walker, namespace);
}

fn walk_namespace(node: Node<'_>, walker: &mut ImplWalker<'_>, namespace: &str) {
    let previous = walker.package.clone();
    walker.package = namespace.to_string();
    if let Some(body) = node.child_by_field_name("body") {
        walk_child_nodes(body, walker, namespace);
    } else {
        walk_child_nodes(node, walker, namespace);
    }
    walker.package = previous;
}

fn walk_named_type(node: Node<'_>, walker: &mut ImplWalker<'_>, namespace: &str) {
    let Some(fact) = find_type_fact(walker, node) else {
        walk_child_nodes(node, walker, namespace);
        return;
    };
    emit_contracts(node, &fact, walker);
    walker.stack.push(fact);
    if let Some(body) = node.child_by_field_name("body") {
        walk_child_nodes(body, walker, namespace);
    }
    walker.stack.pop();
}

fn walk_child_nodes(node: Node<'_>, walker: &mut ImplWalker<'_>, namespace: &str) {
    for child in named_children(node) {
        walk_implementations(child, walker, namespace);
    }
}

fn find_type_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let name = declaration_name(node, walker.source)?;
    let line = line_of(node);
    let original = walker
        .originals
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line && ty.name == name)?;
    canonical_type(walker.types, original).cloned()
}

fn emit_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if let Some(bases) = crate::syntax::child_of_kind(node, "base_list") {
        collect_base_names(bases, walker.source, &mut contracts);
    }
    record_resolved_contracts(implementor, contracts, walker);
}

fn collect_base_names(node: Node<'_>, source: &str, out: &mut Vec<(String, u32)>) {
    for child in named_children(node) {
        if child.kind() == "primary_constructor_base_type" {
            if let Some(name) = named_children(child)
                .into_iter()
                .find_map(|item| type_node_name(item, source))
            {
                out.push((name, line_of(child)));
            }
            continue;
        }
        if let Some(name) = type_node_name(child, source) {
            out.push((name, line_of(child)));
        }
    }
}

fn record_resolved_contracts(
    implementor: &TypeFact,
    contracts: Vec<(String, u32)>,
    walker: &mut ImplWalker<'_>,
) {
    for (raw, line) in contracts {
        if is_skipped_base(&raw) || raw == implementor.qualified_name {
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

fn join_namespace(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else if name.is_empty() {
        parent.to_string()
    } else {
        format!("{parent}.{name}")
    }
}
