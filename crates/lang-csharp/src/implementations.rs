use crate::arity::{argument_count, WantedType};
use crate::extract::{file_namespaces, Declared};
use crate::imports::{file_usings, names_same, resolve_usings};
use crate::index::TypeIndex;
use crate::index::TypeSites;
use crate::names::{alternatives, resolve_type_name};
use crate::references::ReferenceScan;
use crate::syntax::{
    base_name, child_of_kind, dotted_name, is_skipped_base, is_type_declaration, line_of,
    named_children, type_node_name,
};
use crate::values::ValueNames;
use crate::walker::ImplWalker;
use archmonitor_plugin_api::{
    ImplementationFact, LanguageFacts, LanguageId, LinkUse, Site, SourceFile, SourceLinks, TypeFact,
};
use extract_common::{for_each_read, TypeLookup};
use tree_sitter::{Node, Tree};

pub(crate) fn resolve_implementations(
    files: &[SourceFile],
    facts: &mut LanguageFacts,
    originals: &[TypeFact],
    declared: &Declared,
    links: Option<&dyn SourceLinks>,
) {
    let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
    let types = facts.types.clone();
    let index_types = TypeLookup::new(&types);
    let sites = TypeSites::new(&declared.types, &types, links);
    let index = TypeIndex::new(facts);
    let originals = TypeLookup::new(originals);
    let read = |file: &SourceFile, tree: &Tree| {
        let mut found = LanguageFacts::new(LanguageId::csharp());
        resolve_file_implementations(
            file,
            tree,
            &index_types,
            (&index, declared),
            &originals,
            &sites,
            &mut found,
        );
        found
    };
    for_each_read(files, &language, read, |found| {
        facts.edges.extend(found.edges);
        facts.type_uses.extend(found.type_uses);
        facts.unresolved.extend(found.unresolved);
        facts.qualified.extend(found.qualified);
        facts.implementations.extend(found.implementations);
    });
}

/// Adds the edges, unresolved dependencies, and implementations of one file to `facts`.
fn resolve_file_implementations(
    file: &SourceFile,
    tree: &Tree,
    index_types: &TypeLookup<'_>,
    (index, declared): (&TypeIndex, &Declared),
    originals: &TypeLookup<'_>,
    sites: &TypeSites<'_>,
    facts: &mut LanguageFacts,
) {
    let source = file.contents.as_str();
    let mut usings = file_usings(tree.root_node(), source, &file.relative_path);
    resolve_usings(
        &mut usings,
        &file.relative_path,
        file_namespaces(tree.root_node(), source),
        index,
        sites,
        facts,
    );
    for item in &declared.global_usings {
        if !names_same(&usings, item) {
            usings.push(item.clone());
        }
    }
    let values = ValueNames::new(&declared.members, source);
    ReferenceScan {
        source,
        file: &file.relative_path,
        index,
        values: &values,
    }
    .collect(tree.root_node(), facts);
    let mut walker = ImplWalker {
        source,
        file: &file.relative_path,
        package: String::new(),
        values: &values,
        usings: &usings,
        index,
        types: index_types,
        originals,
        sites,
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

    record_type_use(node, walker);
    walk_child_nodes(node, walker, namespace);
}

fn type_position(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    parent.child_by_field_name("type") == Some(node)
        || parent.child_by_field_name("returns") == Some(node)
        || matches!(
            parent.kind(),
            "base_list"
                | "type_argument_list"
                | "nullable_type"
                | "array_type"
                | "pointer_type"
                | "ref_type"
                | "scoped_type"
        )
}

// Only the left side of a member access can name a type. A parameter,
// local, inherited member or field of the same name shadows it.
fn type_token<'a>(node: Node<'a>, walker: &ImplWalker<'_>) -> Option<Node<'a>> {
    let parent = node.parent()?;
    if parent.kind() != "member_access_expression"
        || parent.child_by_field_name("expression") != Some(node)
    {
        return base_name(node).filter(|_| type_position(node));
    }
    let name = dotted_name(node, walker.source)?;
    let first = name.split('.').next()?;
    if walker.values.is_value(node, first) {
        return None;
    }
    if node.kind() == "member_access_expression" {
        base_name(node.child_by_field_name("name")?)
    } else {
        base_name(node)
    }
}

fn record_type_use(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    use archmonitor_plugin_api::{TypeTarget, TypeUseFact};
    let Some(owner) = walker.stack.last() else {
        return;
    };
    let Some(token) = type_token(node, walker) else {
        return;
    };
    let Some(name) = dotted_name(node, walker.source) else {
        return;
    };
    if extract_common::is_type_parameter(node, &name, walker.source) {
        return;
    }
    let wanted = WantedType {
        name: name.trim_start_matches("global::"),
        arity: Some(argument_count(node)),
    };
    let source = resolve_type_name(wanted, owner, walker).or_else(|| {
        let (alias, tail) = wanted.name.split_once('.')?;
        let item = walker
            .usings
            .iter()
            .find(|u| u.alias.as_deref() == Some(alias))?;
        wanted.qualified(&format!("{}.{tail}", item.target), walker.types)
    });
    let candidates = source
        .as_ref()
        .map(|ty| alternatives(wanted, owner, ty, walker))
        .unwrap_or_default();
    let indexed = || {
        walker.sites.referenced(
            &Site::new(walker.file, token.byte_range()),
            LinkUse::TypeReference,
            !candidates.is_empty(),
            wanted,
        )
    };
    let target = match candidates.as_slice() {
        [] => {
            let Some(ty) = source.as_ref().or_else(indexed) else {
                return;
            };
            TypeTarget::Resolved(ty.id.clone())
        }
        [one] => TypeTarget::Resolved(one.id.clone()),
        many => indexed()
            .filter(|ty| many.iter().any(|c| c.id == ty.id))
            .map_or(TypeTarget::Ambiguous, |ty| {
                TypeTarget::Resolved(ty.id.clone())
            }),
    };
    walker.facts.type_uses.push(TypeUseFact {
        owner: owner.id.clone(),
        target,
        file: walker.file.to_path_buf(),
        line: line_of(node),
        type_only: false,
    });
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
    let found = node.child_by_field_name("name").and_then(|name| {
        let site = Site::new(walker.file, name.byte_range());
        let fact = walker.sites.declaration(&site)?;
        Some((site, fact))
    });
    let Some((site, fact)) = found else {
        walk_child_nodes(node, walker, namespace);
        return;
    };
    emit_contracts(node, fact, &site, walker);
    walker.stack.push(fact.clone());
    walk_child_nodes(node, walker, namespace);
    walker.stack.pop();
}

fn walk_child_nodes(node: Node<'_>, walker: &mut ImplWalker<'_>, namespace: &str) {
    for child in named_children(node) {
        walk_implementations(child, walker, namespace);
    }
}

fn emit_contracts(
    node: Node<'_>,
    implementor: &TypeFact,
    declaration: &Site,
    walker: &mut ImplWalker<'_>,
) {
    let Some(bases) = child_of_kind(node, "base_list") else {
        return;
    };
    for child in named_children(bases) {
        // `Base(id)` hands its arguments to the constructor of the base.
        let ty = child.child_by_field_name("type").unwrap_or(child);
        let Some(name) =
            dotted_name(ty, walker.source).or_else(|| type_node_name(ty, walker.source))
        else {
            continue;
        };
        let wanted = WantedType {
            name: name.trim_start_matches("global::"),
            arity: Some(argument_count(ty)),
        };
        if is_skipped_base(wanted.name) {
            continue;
        }
        let source = resolve_type_name(wanted, implementor, walker);
        let indexed = || {
            if !walker.sites.indexed() {
                return None;
            }
            let site = Site::new(walker.file, base_name(ty)?.byte_range());
            let Some(source) = &source else {
                return walker.sites.parent(declaration, &site, wanted, false);
            };
            let choices = alternatives(wanted, implementor, source, walker);
            if choices.iter().all(|ty| ty.id == source.id) {
                return None;
            }
            let target = walker.sites.parent(declaration, &site, wanted, true)?;
            if !choices.iter().any(|choice| choice.id == target.id) {
                walker.sites.reject(&site, LinkUse::Type, true);
                return None;
            }
            Some(target)
        };
        let contract = indexed().or(source.as_ref());
        if let Some(contract) = contract.filter(|ty| ty.id != implementor.id) {
            walker.facts.implementations.push(ImplementationFact {
                implementor: implementor.id.clone(),
                contract: contract.id.clone(),
                file: walker.file.to_path_buf(),
                line: line_of(child),
            });
        }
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
