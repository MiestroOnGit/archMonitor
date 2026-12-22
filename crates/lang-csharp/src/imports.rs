use crate::index::{is_external_import, package_of_type, TypeIndex};
use crate::syntax::{children, line_of, named_children, type_node_name};
use archmonitor_plugin_api::{
    EdgeFact, LanguageFacts, LanguageId, PackageId, UnresolvedDependency,
};
use extract_common::node_text;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Clone, Debug)]
pub(crate) struct UsingDirective {
    pub target: String,
    pub alias: Option<String>,
    pub global: bool,
    pub line: u32,
}

pub(crate) fn collect_file_usings(
    root: Node<'_>,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
    namespaces: &[String],
) {
    let compilation_usings = compilation_unit_usings(root, source);
    let owners = if namespaces.is_empty() {
        vec![String::new()]
    } else {
        namespaces.to_vec()
    };
    for namespace in &owners {
        let package_id = PackageId::new(&LanguageId::csharp(), namespace);
        for item in &compilation_usings {
            push_unresolved(facts, &package_id, file, item);
        }
    }
    collect_namespace_usings(root, source, file, facts, "");
}

pub(crate) fn file_usings(root: Node<'_>, source: &str) -> Vec<UsingDirective> {
    let mut usings = Vec::new();
    collect_all_usings(root, source, &mut usings);
    usings
}

fn compilation_unit_usings(root: Node<'_>, source: &str) -> Vec<UsingDirective> {
    named_children(root)
        .into_iter()
        .filter(|child| child.kind() == "using_directive")
        .filter_map(|child| parse_using(child, source))
        .collect()
}

fn collect_namespace_usings(
    node: Node<'_>,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
    namespace: &str,
) {
    for child in named_children(node) {
        match child.kind() {
            "namespace_declaration" | "file_scoped_namespace_declaration" => {
                let name = crate::syntax::namespace_name(child, source);
                let nested = join_namespace(namespace, &name);
                collect_namespace_usings(child, source, file, facts, &nested);
            }
            "declaration_list" => {
                collect_namespace_usings(child, source, file, facts, namespace);
            }
            "using_directive" if node.kind() != "compilation_unit" => {
                if let Some(item) = parse_using(child, source) {
                    let package_id = PackageId::new(&LanguageId::csharp(), namespace);
                    push_unresolved(facts, &package_id, file, &item);
                }
            }
            _ => {}
        }
    }
}

fn collect_all_usings(node: Node<'_>, source: &str, out: &mut Vec<UsingDirective>) {
    for child in named_children(node) {
        if child.kind() == "using_directive" {
            push_unique_using(child, source, out);
        } else {
            collect_all_usings(child, source, out);
        }
    }
}

fn push_unique_using(node: Node<'_>, source: &str, out: &mut Vec<UsingDirective>) {
    let Some(item) = parse_using(node, source) else {
        return;
    };
    if out.iter().any(|existing| same_using(existing, &item)) {
        return;
    }
    out.push(item);
}

fn same_using(left: &UsingDirective, right: &UsingDirective) -> bool {
    left.target == right.target && left.alias == right.alias && left.global == right.global
}

pub(crate) fn parse_using(node: Node<'_>, source: &str) -> Option<UsingDirective> {
    let alias_node = node.child_by_field_name("name");
    let target = named_children(node)
        .into_iter()
        .find(|child| alias_node != Some(*child))
        .and_then(|child| type_node_name(child, source))
        .or_else(|| using_target_from_text(node, source))?;
    if target.is_empty() {
        return None;
    }
    // `global::` only says that the name starts at the top.
    let target = target
        .strip_prefix("global::")
        .map_or(target.clone(), str::to_string);
    Some(UsingDirective {
        target,
        alias: alias_node
            .map(|name| node_text(name, source).to_string())
            .filter(|name| !name.is_empty()),
        global: using_has_keyword(node, source, "global"),
        line: line_of(node),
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

fn push_unresolved(
    facts: &mut LanguageFacts,
    package_id: &PackageId,
    file: &Path,
    item: &UsingDirective,
) {
    facts.unresolved.push(UnresolvedDependency {
        from_package: Some(package_id.clone()),
        from_file: file.to_path_buf(),
        line: item.line,
        target: item.target.clone(),
        external: false,
        in_test: false,
    });
}

pub(crate) fn resolve_imports(facts: &mut LanguageFacts) {
    let pending = std::mem::take(&mut facts.unresolved);
    let index = TypeIndex::new(facts);

    for item in pending {
        match resolve_import_target(&item.target, &index) {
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
}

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
