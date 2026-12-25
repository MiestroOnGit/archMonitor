use crate::arity::{argument_count, metadata_name, WantedType};
use crate::imports::{file_usings, names_same, resolve_scoped_usings, UsingDirective};
use crate::index::TypeIndex;
use crate::names::resolve_type_name;
use crate::references::ReferenceScan;
use crate::syntax::{
    declaration_name, dotted_name, is_skipped_base, is_type_declaration, line_of, named_children,
    type_node_name,
};
use crate::values::{MemberNames, ValueNames};
use crate::walker::ImplWalker;
use archmonitor_plugin_api::{ImplementationFact, LanguageFacts, LanguageId, SourceFile, TypeFact};
use extract_common::{for_each_read, TypeLookup};
use tree_sitter::{Node, Tree};

pub(crate) fn resolve_implementations(
    files: &[SourceFile],
    facts: &mut LanguageFacts,
    originals: &[TypeFact],
    members: &MemberNames,
    global_usings: &[UsingDirective],
) {
    let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
    let types = facts.types.clone();
    let index_types = TypeLookup::new(&types);
    let index = TypeIndex::new(facts);
    let originals = TypeLookup::new(originals);
    let read = |file: &SourceFile, tree: &Tree| {
        let mut found = LanguageFacts::new(LanguageId::csharp());
        resolve_file_implementations(
            file,
            tree,
            &index_types,
            (&index, members),
            &originals,
            global_usings,
            &mut found,
        );
        found
    };
    for_each_read(files, &language, read, |found| {
        facts.edges.extend(found.edges);
        facts.unresolved.extend(found.unresolved);
        facts.implementations.extend(found.implementations);
    });
}

/// Adds the edges, unresolved dependencies, and implementations of one file to `facts`.
fn resolve_file_implementations(
    file: &SourceFile,
    tree: &Tree,
    index_types: &TypeLookup<'_>,
    (index, members): (&TypeIndex, &MemberNames),
    originals: &TypeLookup<'_>,
    global_usings: &[UsingDirective],
    facts: &mut LanguageFacts,
) {
    let source = file.contents.as_str();
    let mut usings = file_usings(tree.root_node(), source);
    resolve_scoped_usings(&mut usings, &file.relative_path, index, facts);
    for item in global_usings {
        if !names_same(&usings, item) {
            usings.push(item.clone());
        }
    }
    ReferenceScan {
        source,
        file: &file.relative_path,
        index,
        values: &ValueNames::new(members, source),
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
        .named(name)
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line)?;
    walker
        .types
        .qualified(&original.qualified_name)
        .iter()
        .find(|ty| metadata_name(ty) == metadata_name(original))
        .map(|ty| (*ty).clone())
}

fn emit_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if let Some(bases) = crate::syntax::child_of_kind(node, "base_list") {
        collect_base_names(bases, walker.source, &mut contracts);
    }
    record_resolved_contracts(implementor, contracts, walker);
}

/// A name in a base list, with its number of type arguments.
struct BaseName {
    name: String,
    arity: usize,
    line: u32,
}

fn collect_base_names(node: Node<'_>, source: &str, out: &mut Vec<BaseName>) {
    for child in named_children(node) {
        // `Base(id)` hands its arguments to the constructor of the base.
        let ty = child.child_by_field_name("type").unwrap_or(child);
        let name = dotted_name(ty, source).or_else(|| type_node_name(ty, source));
        out.extend(name.map(|name| BaseName {
            name: name.trim_start_matches("global::").to_string(),
            arity: argument_count(ty),
            line: line_of(child),
        }));
    }
}

fn record_resolved_contracts(
    implementor: &TypeFact,
    contracts: Vec<BaseName>,
    walker: &mut ImplWalker<'_>,
) {
    for base in contracts {
        if !is_skipped_base(&base.name) {
            push_resolved_contract(implementor, &base, walker);
        }
    }
}

fn push_resolved_contract(implementor: &TypeFact, base: &BaseName, walker: &mut ImplWalker<'_>) {
    let wanted = WantedType {
        name: &base.name,
        arity: Some(base.arity),
    };
    if let Some(contract) = resolve_type_name(wanted, implementor, walker) {
        if contract.id == implementor.id {
            return;
        }
        walker.facts.implementations.push(ImplementationFact {
            implementor: implementor.id.clone(),
            contract: contract.id,
            file: walker.file.to_path_buf(),
            line: base.line,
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
