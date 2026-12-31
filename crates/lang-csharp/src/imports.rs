use crate::arity::{argument_count, WantedType};
use crate::index::TypeSites;
use crate::index::{is_external_import, package_of_type, TypeIndex};
use crate::syntax::{
    base_name, children, enclosing_namespaces, line_of, named_children, qualify, type_node_name,
};
use archmonitor_plugin_api::{
    EdgeFact, LanguageFacts, LanguageId, LinkUse, PackageId, Site, TypeFact, UnresolvedDependency,
};
use extract_common::node_text;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Clone, Debug)]
pub(crate) struct UsingDirective {
    pub target: String,
    type_site: Option<(Site, usize)>,
    pub alias: Option<String>,
    pub global: bool,
    pub line: u32,
    /// The namespace that holds the directive. Empty at the top of a file.
    pub namespace: String,
    /// Whether `global::` says that the target starts at the top.
    pub rooted: bool,
}

/// Every `using` of a file, with the namespace that holds it.
pub(crate) fn file_usings(root: Node<'_>, source: &str, file: &Path) -> Vec<UsingDirective> {
    let mut usings = Vec::new();
    collect_all_usings(root, source, file, "", &mut usings);
    usings
}

/// Add the `global using` directives of a file that are not known yet.
pub(crate) fn add_global_usings(
    root: Node<'_>,
    source: &str,
    file: &Path,
    known: &mut Vec<UsingDirective>,
) {
    // Few files have any, and only those need the walk.
    if !source.contains("global") {
        return;
    }
    for item in file_usings(root, source, file) {
        if item.global && !names_same(known, &item) {
            known.push(item);
        }
    }
}

/// Whether one of `usings` brings in the same target under the same name.
pub(crate) fn names_same(usings: &[UsingDirective], item: &UsingDirective) -> bool {
    usings
        .iter()
        .any(|existing| existing.target == item.target && existing.alias == item.alias)
}

fn collect_all_usings(
    node: Node<'_>,
    source: &str,
    file: &Path,
    namespace: &str,
    out: &mut Vec<UsingDirective>,
) {
    for child in named_children(node) {
        match child.kind() {
            "using_directive" => out.extend(parse_using(child, source, file, namespace)),
            "namespace_declaration" | "file_scoped_namespace_declaration" => {
                let name = crate::syntax::namespace_name(child, source);
                let nested = join_namespace(namespace, &name);
                collect_all_usings(child, source, file, &nested, out);
            }
            _ => collect_all_usings(child, source, file, namespace, out),
        }
    }
}

fn parse_using(
    node: Node<'_>,
    source: &str,
    file: &Path,
    namespace: &str,
) -> Option<UsingDirective> {
    let alias_node = node.child_by_field_name("name");
    let operand = named_children(node)
        .into_iter()
        .find(|child| alias_node != Some(*child));
    let target = operand
        .and_then(|child| type_node_name(child, source))
        .or_else(|| using_target_from_text(node, source))?;
    if target.is_empty() {
        return None;
    }
    // `global::` only says that the name starts at the top.
    let rooted = target.strip_prefix("global::");
    let type_site = operand
        .filter(|_| alias_node.is_some() || using_has_keyword(node, source, "static"))
        .and_then(|ty| {
            Some((
                Site::new(file, base_name(ty)?.byte_range()),
                argument_count(ty),
            ))
        });
    Some(UsingDirective {
        type_site,
        target: rooted.unwrap_or(&target).to_string(),
        alias: alias_node
            .map(|name| node_text(name, source).to_string())
            .filter(|name| !name.is_empty()),
        global: using_has_keyword(node, source, "global"),
        line: line_of(node),
        namespace: namespace.to_string(),
        rooted: rooted.is_some(),
    })
}

fn using_target_from_text(node: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(node, source);
    let trimmed = text.trim().trim_end_matches(';').trim();
    let without_global = trimmed.strip_prefix("global").unwrap_or(trimmed).trim();
    let without_using = without_global.strip_prefix("using")?.trim();
    let without_static = without_using
        .strip_prefix("static")
        .unwrap_or(without_using)
        .trim();
    let target = without_static
        .rsplit_once('=')
        .map(|(_, value)| value)
        .unwrap_or(without_static)
        .trim();
    if target.is_empty() {
        None
    } else {
        Some(crate::syntax::normalize_type_name(target))
    }
}

fn using_has_keyword(node: Node<'_>, source: &str, keyword: &str) -> bool {
    children(node)
        .into_iter()
        .any(|child| node_text(child, source) == keyword)
}

/// A `using` as written, until the index tells what it names.
fn pending_import(
    package_id: &PackageId,
    file: &Path,
    item: &UsingDirective,
) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(package_id.clone()),
        from_file: file.to_path_buf(),
        line: item.line,
        target: item.target.clone(),
        external: false,
        in_test: false,
    }
}

/// Top-level usings belong to every namespace in the file. A directive in
/// a namespace only belongs to that scope and may use a relative target.
pub(crate) fn resolve_usings(
    usings: &mut [UsingDirective],
    file: &Path,
    mut namespaces: Vec<String>,
    index: &TypeIndex,
    sites: &TypeSites,
    facts: &mut LanguageFacts,
) {
    if namespaces.is_empty() {
        namespaces.push(String::new())
    }
    for item in usings {
        let owners = if item.namespace.is_empty() {
            namespaces.as_slice()
        } else {
            std::slice::from_ref(&item.namespace)
        };
        let (target, mut resolution) = resolve_scoped_target(item, index);
        if let Some(ty) = item.linked_type(&target, index, sites) {
            resolution = ImportResolution::Package {
                package: package_of_type(ty).to_string(),
                file: (!sites.several_files(ty)).then(|| ty.file.clone()),
            };
        }
        for namespace in owners {
            let package_id = PackageId::new(&LanguageId::csharp(), namespace);
            let pending = pending_import(&package_id, file, item);
            record_import(facts, pending, resolution.clone());
        }
        item.target = target;
    }
}

impl UsingDirective {
    /// A namespace import never selects one of its files. Static imports
    /// and aliases can point to a particular generic or partial type.
    pub(crate) fn linked_type<'a>(
        &self,
        target: &str,
        index: &TypeIndex,
        sites: &TypeSites<'a>,
    ) -> Option<&'a TypeFact> {
        let (site, arity) = self.type_site.as_ref()?;
        let wanted = WantedType {
            name: target,
            arity: Some(*arity),
        };
        let source = index.qualified(target);
        if source.is_some_and(|ty| {
            !index.ambiguous(target) && wanted.matches(ty) && !sites.several_files(ty)
        }) || index.packages.contains(target)
        {
            return None;
        }
        let found = sites.referenced(site, LinkUse::Import, source.is_some(), wanted)?;
        if found.qualified_name == target && wanted.matches(found) {
            return Some(found);
        }
        sites.reject(site, LinkUse::Import, source.is_some());
        None
    }
}

/// The innermost namespace in which the target names something of the project.
fn resolve_scoped_target(item: &UsingDirective, index: &TypeIndex) -> (String, ImportResolution) {
    let around = enclosing_namespaces(&item.namespace);
    let mut targets = around
        .filter(|namespace| !namespace.is_empty() && !item.rooted)
        .map(|namespace| qualify(namespace, &item.target));
    let found = targets.find_map(|target| {
        let resolution = resolve_import_target(&target, index);
        matches!(resolution, ImportResolution::Package { .. }).then_some((target, resolution))
    });
    found.unwrap_or_else(|| {
        let in_full = resolve_import_target(&item.target, index);
        (item.target.clone(), in_full)
    })
}

fn record_import(
    facts: &mut LanguageFacts,
    item: UnresolvedDependency,
    resolution: ImportResolution,
) {
    match resolution {
        ImportResolution::Package { package, file } => {
            push_resolved_import(facts, item, package, file);
        }
        ImportResolution::Unresolved { external } => {
            facts
                .unresolved
                .push(UnresolvedDependency { external, ..item });
        }
    }
}

#[derive(Clone)]
enum ImportResolution {
    Package {
        package: String,
        file: Option<PathBuf>,
    },
    Unresolved {
        external: bool,
    },
}

fn push_resolved_import(
    facts: &mut LanguageFacts,
    item: UnresolvedDependency,
    package: String,
    file: Option<PathBuf>,
) {
    if let Some(from_package) = item.from_package.clone() {
        facts.edges.push(EdgeFact {
            from_package,
            from_file: item.from_file,
            to_package: PackageId::new(&LanguageId::csharp(), &package),
            to_file: file,
            line: item.line,
            raw_target: item.target,
            in_test: false,
            type_only: false,
        });
    }
}

fn resolve_import_target(target: &str, index: &TypeIndex) -> ImportResolution {
    if let Some(ty) = index.qualified(target) {
        return ImportResolution::Package {
            package: package_of_type(ty).to_string(),
            file: Some(ty.file.clone()),
        };
    }

    if let Some(resolution) = resolve_member_import(target, index) {
        return resolution;
    }

    if index.packages.contains(target) {
        return ImportResolution::Package {
            package: target.to_string(),
            file: None,
        };
    }

    ImportResolution::Unresolved {
        external: is_external_import(target, index),
    }
}

fn resolve_member_import(path: &str, index: &TypeIndex) -> Option<ImportResolution> {
    let (parent, _) = path.rsplit_once('.')?;
    if let Some(ty) = index.qualified(parent) {
        return Some(ImportResolution::Package {
            package: package_of_type(ty).to_string(),
            file: Some(ty.file.clone()),
        });
    }
    if !index.packages.contains(parent) {
        return None;
    }
    resolve_package_member(path, parent, index)
}

fn resolve_package_member(path: &str, parent: &str, index: &TypeIndex) -> Option<ImportResolution> {
    let simple = path.rsplit('.').next().unwrap_or(path);
    let matches = index.types_in_package(parent, simple);
    if matches.len() == 1 {
        return Some(ImportResolution::Package {
            package: parent.to_string(),
            file: Some(matches[0].file.clone()),
        });
    }
    None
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
