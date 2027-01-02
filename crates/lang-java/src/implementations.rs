use crate::index::TypeIndex;
use crate::names::{names_in_scope, resolve_type_name};
use crate::references::ReferenceScan;
use crate::syntax::{
    child_of_kind, is_type_declaration, line_of, named_children, package_name, type_node_name,
};
use crate::walker::ImplWalker;
use archmonitor_plugin_api::{
    LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceFile, SupertypeFact, TypeFact,
};
use extract_common::{for_each_parsed, JvmPeers, TypeLookup};
use tree_sitter::{Node, Tree};

pub(crate) fn resolve_implementations(
    files: &[SourceFile],
    kotlin: &JvmPeers,
    index: &TypeIndex,
    facts: &mut LanguageFacts,
) {
    let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
    let index_types = TypeLookup::new(&index.types);
    for_each_parsed(files, &language, |file, tree| {
        resolve_file_implementations(file, tree, &index_types, (index, kotlin), facts);
    });
}

fn resolve_file_implementations(
    file: &SourceFile,
    tree: &Tree,
    index_types: &TypeLookup<'_>,
    (index, kotlin): (&TypeIndex, &JvmPeers),
    facts: &mut LanguageFacts,
) {
    let source = file.contents.as_str();
    let package = package_name(tree.root_node(), source);
    let imports = crate::imports::file_imports(tree.root_node(), source);
    ReferenceScan {
        source,
        file: &file.relative_path,
        package: &package,
        index,
        kotlin,
        values: extract_common::jvm_values(tree.root_node(), source),
    }
    .collect(tree.root_node(), facts);
    let mut walker = ImplWalker {
        source,
        file: &file.relative_path,
        package: &package,
        imports: &imports,
        types: index_types,
        index,
        kotlin,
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

    if matches!(node.kind(), "type_identifier" | "scoped_type_identifier") {
        record_type_use(node, walker);
    }
    walk_child_nodes(node, walker);
}

fn record_type_use(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    let Some(owner) = walker.stack.last() else {
        return;
    };
    if node
        .parent()
        .is_some_and(|p| p.kind() == "scoped_type_identifier")
    {
        return;
    }
    let Some((name, token)) = type_node_name(node, walker.source) else {
        return;
    };
    if extract_common::is_type_parameter(node, &name, walker.source) {
        return;
    }
    let (names, stars) = names_in_scope(&name, owner, walker);
    walker
        .facts
        .type_uses
        .push(archmonitor_plugin_api::TypeUseFact {
            owner: owner.id.clone(),
            target: archmonitor_plugin_api::TypeTarget::Jvm {
                names,
                stars,
                site: Some(Site::new(walker.file, token.byte_range())),
            },
            file: walker.file.to_path_buf(),
            line: line_of(node),
            type_only: false,
        });
}

fn is_anonymous_host(node: Node<'_>) -> bool {
    node.kind() == "object_creation_expression" || node.kind() == "enum_constant"
}

fn walk_named_type(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    let name = node
        .child_by_field_name("name")
        .map(|token| Site::new(walker.file, token.byte_range()));
    let found = name
        .as_ref()
        .and_then(|site| Some((site, walker.index.declaration(site)?)));
    let Some((site, fact)) = found else {
        walk_child_nodes(node, walker);
        return;
    };
    emit_contracts(node, fact, site, walker);
    walker.stack.push(fact.clone());
    walk_child_nodes(node, walker);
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

fn find_anonymous_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let line = line_of(node);
    let name = format!("$anon{line}");
    walker
        .types
        .named(&name)
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line)
        .map(|ty| (*ty).clone())
}

struct Parent {
    name: String,
    site: Option<Site>,
    line: u32,
}

fn parent(node: Node<'_>, walker: &ImplWalker<'_>) -> Option<Parent> {
    let (name, token) = type_node_name(node, walker.source)?;
    Some(Parent {
        name,
        site: Some(Site::new(walker.file, token.byte_range())),
        line: line_of(node),
    })
}

fn emit_contracts(
    node: Node<'_>,
    implementor: &TypeFact,
    site: &Site,
    walker: &mut ImplWalker<'_>,
) {
    let mut contracts = Vec::new();
    if let Some(superclass) = node.child_by_field_name("superclass") {
        contracts.extend(parent(superclass, walker));
    }
    if let Some(interfaces) = node.child_by_field_name("interfaces") {
        collect_type_list_names(interfaces, walker, &mut contracts);
    }
    if let Some(extends) = child_of_kind(node, "extends_interfaces") {
        collect_type_list_names(extends, walker, &mut contracts);
    }
    for contract in contracts {
        push_resolved_contract(implementor, Some(site), contract, walker);
    }
}

fn emit_anonymous_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let contract = if node.kind() == "object_creation_expression" {
        node.child_by_field_name("type")
            .and_then(|ty| parent(ty, walker))
    } else {
        walker.stack.last().map(|ty| Parent {
            name: ty.qualified_name.clone(),
            site: None,
            line: line_of(node),
        })
    };
    if let Some(contract) = contract {
        push_resolved_contract(implementor, None, contract, walker);
    }
}

fn push_resolved_contract(
    implementor: &TypeFact,
    site: Option<&Site>,
    contract: Parent,
    walker: &mut ImplWalker<'_>,
) {
    let raw = contract.name.as_str();
    if raw == "java.lang.Object" || raw == "Object" || raw == implementor.qualified_name {
        return;
    }
    let mut own = resolve_type_name(raw, implementor, walker).unwrap_or_default();
    let (names, stars) = names_in_scope(raw, implementor, walker);
    let target = contract
        .site
        .as_ref()
        .and_then(|token| walker.index.links?.reference(token, LinkUse::Type, false));
    if let Some(found) = indexed_parent(walker, site, &contract, &own, &stars, target.as_ref()) {
        own = vec![found.clone()];
    }
    if own.iter().any(|own| own.id == implementor.id) {
        return;
    }
    let fact = SupertypeFact {
        implementor: implementor.id.clone(),
        names,
        file: walker.file.to_path_buf(),
        line: contract.line,
    };
    walker.kotlin.record_supertype(
        fact,
        &own,
        target,
        stars,
        walker.index.links.zip(site),
        walker.facts,
    );
}

/// Only a type declaration can settle a missing parent or select a copy.
/// Compiler-generated method relationships never have such a site.
fn indexed_parent<'a>(
    walker: &'a ImplWalker<'_>,
    implementor: Option<&Site>,
    parent: &Parent,
    copies: &[TypeFact],
    stars: &[String],
    target: Option<&Site>,
) -> Option<&'a TypeFact> {
    let index = walker.index;
    let star = copies
        .first()
        .is_some_and(|ty| stars.contains(&ty.qualified_name));
    let all = copies
        .first()
        .map(|ty| walker.types.copies(&ty.qualified_name));
    if let [one] = copies {
        let same_package = one.package_id.as_str().strip_prefix("java:") == Some(walker.package);
        let imported_copy = !same_package && one.file != walker.file && all?.len() > 1;
        if !imported_copy && (!star || stars.len() < 2) {
            return None;
        }
    }
    // A nested type may be inherited. In Base.Port the compiler can
    // therefore identify Holder.Port even when Base declares no Port.
    let simple = parent.name.rsplit('.').next()?;
    let candidate = |ty: &&TypeFact| {
        all.is_some_and(|copies| copies.iter().any(|copy| copy.id == ty.id))
            || star && stars.contains(&ty.qualified_name)
            || copies.is_empty() && ty.name == simple
    };
    let token = parent.site.as_ref()?;
    let links = index.links?;
    let direct = target
        .and_then(|site| index.declaration(site))
        .filter(candidate);
    let found = direct.or_else(|| {
        let parents = index.parents(implementor?);
        let mut matching = parents.into_iter().filter(candidate);
        let first = matching.next()?;
        matching.all(|other| other.id == first.id).then_some(first)
    });
    let alternatives = star
        && stars.iter().any(|name| {
            copies.first().is_some_and(|ty| ty.qualified_name != *name)
                && !walker.types.copies(name).is_empty()
        });
    // The direct occurrence is optional when a unique relationship decides.
    // Otherwise the original type lookup was necessary to select a local copy.
    if found.is_none() && (all.is_some_and(|types| types.len() > 1) || alternatives) {
        let request = LinkRequest::new(token, LinkUse::Type, LinkQuestion::Definition, true);
        links.finish(request, false);
    }
    found
}

fn collect_type_list_names(node: Node<'_>, walker: &ImplWalker<'_>, out: &mut Vec<Parent>) {
    if !is_type_list_container(node.kind()) {
        if let Some(found) = parent(node, walker) {
            out.push(found);
            return;
        }
    }
    for child in named_children(node) {
        collect_type_list_names(child, walker, out);
    }
}

fn is_type_list_container(kind: &str) -> bool {
    matches!(
        kind,
        "super_interfaces" | "extends_interfaces" | "type_list" | "superclass"
    )
}
