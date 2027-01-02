//! Resolve imports, supertypes, and qualified names once every file is known.

use crate::aliases::AliasLinks;
use crate::collect::{Import, PendingFile};
use crate::index::TypeIndex;
use crate::injections::PLAIN_TYPES;
use crate::multiplatform::join_halves;
use crate::syntax::qualify;
use crate::types::Supertype;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, Site, SourceLinks,
    SupertypeFact, TypeFact, UnresolvedDependency,
};
use extract_common::{DataTypes, JvmPeers};
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) fn resolve(
    cx: &ExtractContext,
    mut files: Vec<PendingFile>,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let java = JvmPeers::new(&cx.files, LanguageId::java());
    let joined = join_halves(&mut files, facts);
    let alias_links = links.map(|links| AliasLinks::new(&files, links));
    let types = alias_links.as_ref().map(|links| links as &dyn SourceLinks);
    resolve_injections(&mut files, facts, &java, types, &joined);
    let index = TypeIndex::new(facts, &mut files, &joined, links, alias_links.as_ref());
    let mut aliases = Aliases::new();
    for file in &files {
        for (name, target) in &file.type_aliases {
            aliases
                .entry(qualify(&file.package, name))
                .or_default()
                .push((file, target));
        }
    }
    for file in &files {
        for import in &file.imports {
            resolve_import(file, import, &index, &java, links, facts);
        }
        resolve_references(file, &index, &java, links, facts);
        for reference in &file.references {
            let Some((target, name)) =
                reference_target(&reference.name, &reference.sites, &index, &java)
            else {
                continue;
            };
            let Some(edge) = edge(file, target, reference.line, &name) else {
                continue;
            };
            if edge.to_package.as_str().starts_with("java:") {
                java.record_import(&edge, &reference.sites, links, facts);
            }
            facts.edges.push(edge);
        }
        record_type_uses(file, &index, &aliases, facts);
        for supertype in &file.supertypes {
            let target = supertype
                .site
                .as_ref()
                .and_then(|site| types?.definition(site));
            let (names, stars, own, alias_copies) = resolve_supertype(
                file,
                supertype,
                &index,
                &aliases,
                alias_links.as_ref().zip(target.as_ref()),
            );
            let own = index
                .parent(
                    supertype,
                    target.as_ref(),
                    &names,
                    &stars,
                    own,
                    alias_copies,
                )
                .or(own);
            let fact = SupertypeFact {
                implementor: supertype.implementor.clone(),
                names,
                file: file.path.clone(),
                line: supertype.line,
            };
            java.record_supertype(
                fact,
                own,
                target,
                stars,
                links.zip(supertype.declaration.as_ref()),
                facts,
            );
        }
    }
}

fn resolve_references(
    file: &PendingFile,
    index: &TypeIndex,
    java: &JvmPeers,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    for reference in &file.references {
        let Some((target, name)) = reference_target(&reference.name, &reference.sites, index, java)
        else {
            facts.qualified.push(extract_common::qualified_library(
                file.package_id(),
                &file.path,
                reference.line,
                &reference.name,
            ));
            continue;
        };
        let Some(edge) = edge(file, target, reference.line, &name) else {
            continue;
        };
        if edge.to_package.as_str().starts_with("java:") {
            java.record_import(&edge, &reference.sites, links, facts);
        }
        facts.edges.push(edge);
    }
}

fn record_type_uses(
    file: &PendingFile,
    index: &TypeIndex,
    aliases: &Aliases<'_>,
    facts: &mut LanguageFacts,
) {
    use archmonitor_plugin_api::{TypeTarget, TypeUseFact};
    for reference in &file.type_uses {
        let (names, stars, _, alias_copies) =
            resolve_supertype(file, reference, index, aliases, None);
        let target = if alias_copies {
            TypeTarget::Ambiguous
        } else {
            TypeTarget::Jvm {
                names,
                stars,
                site: reference.site.clone(),
            }
        };
        facts.type_uses.push(TypeUseFact {
            owner: reference.implementor.clone(),
            target,
            file: file.path.clone(),
            line: reference.line,
            type_only: false,
        });
    }
}

fn resolve_injections(
    files: &mut [PendingFile],
    facts: &mut LanguageFacts,
    java: &JvmPeers,
    types: Option<&dyn SourceLinks>,
    joined: &std::collections::HashSet<archmonitor_plugin_api::TypeId>,
) {
    let mut data_types = DataTypes::default();
    let mut sites = Vec::new();
    for file in files {
        facts
            .sites
            .declarations
            .extend(file.declarations.iter().filter_map(|(site, at)| {
                let id = &facts.types[*at].id;
                (!joined.contains(id)).then(|| (site.clone(), id.clone()))
            }));
        if java.present() && types.is_some() {
            facts
                .sites
                .data
                .extend(file.data_types.iter().map(|(_, site)| site.clone()));
        }
        for (name, site) in file.data_types.drain(..) {
            data_types.declare_at(&name, Vec::new(), site);
        }
        sites.append(&mut file.injections);
    }
    java.filter_injections(&data_types, &PLAIN_TYPES, facts, types, &sites);
}

/// Type aliases by qualified name, with the file that declares each and the type
/// as written there.
type Aliases<'a> = HashMap<String, Vec<(&'a PendingFile, &'a str)>>;

struct Target {
    package: PackageId,
    file: Option<PathBuf>,
}

impl Target {
    fn of(ty: &TypeFact) -> Self {
        Self {
            package: ty.package_id.clone(),
            file: Some(ty.file.clone()),
        }
    }
}

/// What a dotted name in code stands for: a type, a top-level function or
/// property, or a Java class.
fn reference_target(
    name: &str,
    sites: &[Site],
    index: &TypeIndex,
    java: &JvmPeers,
) -> Option<(Target, String)> {
    if let Some(ty) = index.longest_prefix(name) {
        let site = sites.get(ty.qualified_name.matches('.').count());
        let ty = index.imported_copy(ty, site).unwrap_or(ty);
        return Some((Target::of(ty), ty.qualified_name.clone()));
    }
    if let Some((package, member, file)) = index.top_level_member(name, sites) {
        let target = Target {
            package: crate::packages::package_id(package),
            file,
        };
        return Some((target, qualify(package, member)));
    }
    let (package, file) = java.named_in_code(name)?;
    Some((Target { package, file }, name.to_string()))
}

fn resolve_import(
    file: &PendingFile,
    import: &Import,
    index: &TypeIndex,
    java: &JvmPeers,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    let target = import.target();
    if let Some(found) = import_target(import, index) {
        if let Some(edge) = edge(file, found, import.line, &target) {
            // An otherwise unresolved member of a shared package may be Java.
            if edge.to_file.is_none() && !index.has_member(&import.path) {
                java.record_import(&edge, &import.sites, links, facts);
            }
            facts.edges.push(edge);
        }
        return;
    }
    let item = UnresolvedDependency {
        from_package: Some(file.package_id()),
        from_file: file.path.clone(),
        line: import.line,
        external: !index.looks_like_project(&target),
        target,
        in_test: false,
    };
    match java.resolve(&item) {
        Some(Some(edge)) => {
            java.record_import(&edge, &import.sites, links, facts);
            facts.edges.push(edge);
        }
        Some(None) => {}
        None => facts.unresolved.push(item),
    }
}

fn import_target(import: &Import, index: &TypeIndex) -> Option<Target> {
    if let Some(ty) = index.longest_prefix(&import.path) {
        let site = import
            .sites
            .get(ty.qualified_name.matches('.').count())
            .filter(|_| !import.wildcard);
        let ty = index.imported_copy(ty, site).unwrap_or(ty);
        return Some(Target::of(ty));
    }
    // `import shop.store.*`, or a top-level function: `import shop.store.open`.
    let package = if import.wildcard {
        import.path.as_str()
    } else {
        import.path.rsplit_once('.')?.0
    };
    index.has_package(package).then(|| Target {
        package: crate::packages::package_id(package),
        file: if import.wildcard {
            None
        } else {
            index.member_file(&import.path, &import.sites)
        },
    })
}

/// The name alone, because Java and Kotlin share their packages.
fn package_name(id: &PackageId) -> &str {
    id.as_str().split_once(':').map_or("", |(_, name)| name)
}

fn edge(file: &PendingFile, target: Target, line: u32, raw_target: &str) -> Option<EdgeFact> {
    let from_package = file.package_id();
    if package_name(&target.package) == file.package {
        return None;
    }
    Some(EdgeFact {
        from_package,
        from_file: file.path.clone(),
        to_package: target.package,
        to_file: target.file,
        line,
        raw_target: raw_target.to_string(),
        in_test: false,
        type_only: false,
    })
}

/// Look a supertype up, through any type aliases. The names are all that it can
/// stand for, up to the Kotlin type that was found.
fn resolve_supertype<'a>(
    file: &PendingFile,
    supertype: &Supertype,
    index: &'a TypeIndex,
    aliases: &Aliases<'_>,
    linked: Option<(&AliasLinks, &Site)>,
) -> (Vec<String>, Vec<String>, Option<&'a TypeFact>, bool) {
    let mut alias_copies = false;
    let (mut file, mut scope) = (file, supertype.scope.as_str());
    let mut name = supertype.name.as_str();
    let mut names = Vec::new();
    // Aliases that name each other in a circle do not compile.
    for _ in 0..=aliases.len() {
        let mut alias = None;
        let (choices, stars) = names_in_scope(file, scope, name);
        for candidate in choices {
            if let Some(ty) = index.get(&candidate) {
                names.push(candidate);
                return (names, stars, Some(ty), alias_copies);
            }
            alias = aliases.get(&candidate).and_then(|copies| {
                alias_copies |= copies.len() > 1;
                let selected =
                    linked.and_then(|(links, site)| links.select(copies, &candidate, site));
                selected.or_else(|| copies.last())
            });
            if alias.is_some() {
                break;
            }
            names.push(candidate);
        }
        let Some((declaring, target)) = alias else {
            return (names, stars, None, alias_copies);
        };
        (file, scope, name) = (declaring, declaring.package.as_str(), target);
    }
    (names, Vec::new(), None, alias_copies)
}

/// The qualified names that `name` can stand for, in the order Kotlin tries them:
/// enclosing types, explicit imports, the package, then wildcard imports. An
/// explicit import hides what comes after it, also when it names a library.
fn names_in_scope(file: &PendingFile, scope: &str, name: &str) -> (Vec<String>, Vec<String>) {
    let mut names = Vec::new();
    let mut enclosing = scope;
    while enclosing.len() > file.package.len() {
        names.push(qualify(enclosing, name));
        enclosing = enclosing.rsplit_once('.').map_or("", |(outer, _)| outer);
    }
    let (head, tail) = name.split_once('.').unwrap_or((name, ""));
    let explicit = file.imports.iter().filter(|import| !import.wildcard);
    let imported: Vec<String> = explicit
        .filter(|import| import.local_name() == head)
        .map(|import| qualify(&import.path, tail))
        .map(|name| name.trim_end_matches('.').to_string())
        .collect();
    if !imported.is_empty() {
        names.extend(imported);
        return (names, Vec::new());
    }
    names.push(qualify(&file.package, name));
    let wildcards = file.imports.iter().filter(|import| import.wildcard);
    let mut stars: Vec<_> = wildcards
        .map(|import| qualify(&import.path, name))
        .collect();
    stars.retain(|candidate| !names.contains(candidate));
    names.extend(stars.iter().cloned());
    names.push(name.to_string());
    (names, stars)
}
