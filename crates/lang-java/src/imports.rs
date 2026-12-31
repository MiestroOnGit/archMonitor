use crate::index::{is_external_import, package_of_type, TypeIndex};
use crate::syntax::{child_of_kind, line_of, named_children};
use crate::Pending;
use archmonitor_plugin_api::{
    EdgeFact, LanguageFacts, LanguageId, PackageId, Site, TypeFact, UnresolvedDependency,
};
use extract_common::JvmPeers;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

pub(crate) fn collect_imports(
    root: Node<'_>,
    source: &str,
    package_id: &PackageId,
    file: &Path,
    pending: &mut Pending,
) {
    for child in named_children(root) {
        if child.kind() != "import_declaration" {
            continue;
        }
        if let Some(target) = import_target(child, source) {
            let sites = child_of_kind(child, "scoped_identifier")
                .map(|name| JvmPeers::segments(name, source, file, &target))
                .unwrap_or_default();
            let item = UnresolvedDependency {
                from_package: Some(package_id.clone()),
                from_file: file.to_path_buf(),
                line: line_of(child),
                target,
                external: false,
                in_test: false,
            };
            pending.imports.push((item, sites));
        }
    }
}

pub(crate) fn file_imports(root: Node<'_>, source: &str) -> Vec<String> {
    let children = named_children(root);
    children
        .into_iter()
        .filter(|child| child.kind() == "import_declaration")
        .filter_map(|child| import_target(child, source))
        .collect()
}

pub(crate) fn import_target(node: Node<'_>, source: &str) -> Option<String> {
    let mut parts = Vec::new();
    let mut wildcard = false;
    for child in named_children(node) {
        match child.kind() {
            "identifier" | "scoped_identifier" => {
                parts.push(crate::syntax::dotted_name(child, source))
            }
            "asterisk" => wildcard = true,
            _ => {}
        }
    }
    let mut target = parts.join(".");
    if target.is_empty() {
        return None;
    }
    if wildcard {
        target.push_str(".*");
    }
    Some(target)
}

pub(crate) fn resolve_imports(
    kotlin: &JvmPeers,
    facts: &mut LanguageFacts,
    index: &TypeIndex,
    pending: Vec<(UnresolvedDependency, Vec<Site>)>,
) {
    for (item, sites) in pending {
        match resolve_import_target(&item.target, index) {
            ImportResolution::Package { package, file } => {
                let file = file.or_else(|| {
                    (!item.target.ends_with(".*")).then_some(())?;
                    let owner = index.longest_qualified_prefix(&item.target)?;
                    let ty = index.indexed_copy(owner, &sites)?;
                    (package_of_type(ty) == package).then(|| ty.file.clone())
                });
                push_resolved_import(facts, item, package, file);
            }
            ImportResolution::Unresolved { external } => match kotlin.resolve(&item) {
                Some(Some(edge)) => {
                    kotlin.record_import(&edge, &sites, index.links, facts);
                    facts.edges.push(edge);
                }
                Some(None) => {}
                None => facts
                    .unresolved
                    .push(UnresolvedDependency { external, ..item }),
            },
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
            to_package: PackageId::new(&LanguageId::java(), &package),
            to_file: file,
            line: item.line,
            raw_target: item.target,
            in_test: item.in_test,
            type_only: false,
        });
    }
}

fn resolve_import_target(target: &str, index: &TypeIndex) -> ImportResolution {
    let wildcard = target.ends_with(".*");
    let path = target.trim_end_matches(".*");

    if wildcard {
        return resolve_wildcard_import(path, index);
    }
    resolve_exact_import(path, index)
}

fn resolve_wildcard_import(path: &str, index: &TypeIndex) -> ImportResolution {
    if index.packages.contains(path) {
        return ImportResolution::Package {
            package: path.to_string(),
            file: None,
        };
    }
    if let Some(found) = type_import(path, index) {
        return found;
    }
    unresolved_import(path, index)
}

fn resolve_exact_import(path: &str, index: &TypeIndex) -> ImportResolution {
    if let Some(found) = type_import(path, index) {
        return found;
    }

    if let Some(resolution) = resolve_member_import(path, index) {
        return resolution;
    }

    if index.packages.contains(path) {
        return ImportResolution::Package {
            package: path.to_string(),
            file: None,
        };
    }

    unresolved_import(path, index)
}

/// The import of a type by its name. Two source trees may declare the same
/// type, and its package is then the dependency, whichever copy a build uses.
fn type_import(name: &str, index: &TypeIndex) -> Option<ImportResolution> {
    let copies = index.copies(name);
    Some(ImportResolution::Package {
        package: package_of_type(copies.first()?).to_string(),
        file: only_file(&copies),
    })
}

/// The file of a type, unless it has copies in several.
fn only_file(copies: &[&TypeFact]) -> Option<PathBuf> {
    match copies {
        [only] => Some(only.file.clone()),
        _ => None,
    }
}

fn resolve_member_import(path: &str, index: &TypeIndex) -> Option<ImportResolution> {
    let (parent, _) = path.rsplit_once('.')?;
    if let Some(found) = type_import(parent, index) {
        return Some(found);
    }
    if !index.packages.contains(parent) {
        return None;
    }
    Some(resolve_package_member(path, parent, index))
}

fn resolve_package_member(path: &str, parent: &str, index: &TypeIndex) -> ImportResolution {
    let simple = path.rsplit('.').next().unwrap_or(path);
    let matches = index.types_in_package(parent, simple);
    if !matches.is_empty() {
        return ImportResolution::Package {
            package: parent.to_string(),
            file: only_file(&matches),
        };
    }
    ImportResolution::Unresolved {
        external: is_external_import(path, index),
    }
}

fn unresolved_import(path: &str, index: &TypeIndex) -> ImportResolution {
    ImportResolution::Unresolved {
        external: is_external_import(path, index),
    }
}
