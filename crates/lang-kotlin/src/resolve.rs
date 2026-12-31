//! Resolve imports, supertypes, and qualified names once every file is known.

use crate::collect::{Import, PendingFile};
use crate::index::TypeIndex;
use crate::injections::PLAIN_TYPES;
use crate::multiplatform::join_halves;
use crate::syntax::qualify;
use crate::types::Supertype;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, SourceLinks, SupertypeFact,
    TypeFact, UnresolvedDependency,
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
    let mut data_types = DataTypes::default();
    let mut sites = Vec::new();
    for file in &mut files {
        for (name, site) in file.data_types.drain(..) {
            data_types.declare_at(&name, Vec::new(), site);
        }
        sites.append(&mut file.injections);
    }
    data_types.drop_indexed(&PLAIN_TYPES, facts, links, &sites);
    let joined = join_halves(&mut files, facts);
    let index = TypeIndex::new(facts, &mut files, &joined, links);
    let java = JvmPeers::new(&cx.files, LanguageId::java());
    let aliases: Aliases<'_> = files
        .iter()
        .flat_map(|file| {
            let aliases = file.type_aliases.iter();
            aliases
                .map(move |(name, target)| (qualify(&file.package, name), (file, target.as_str())))
        })
        .collect();
    for file in &files {
        for import in &file.imports {
            resolve_import(file, import, &index, &java, facts);
        }
        for reference in &file.references {
            if let Some((target, name)) = reference_target(&reference.name, &index, &java) {
                push_edge(file, target, reference.line, &name, facts);
            }
        }
        for supertype in &file.supertypes {
            let (names, own) = resolve_supertype(file, supertype, &index, &aliases);
            let own = index.parent(supertype, &names, own).or(own);
            let fact = SupertypeFact {
                implementor: supertype.implementor.clone(),
                names,
                file: file.path.clone(),
                line: supertype.line,
            };
            java.record_supertype(fact, own, facts);
        }
    }
}

/// Type aliases by qualified name, with the file that declares each and the type
/// as written there.
type Aliases<'a> = HashMap<String, (&'a PendingFile, &'a str)>;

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
fn reference_target(name: &str, index: &TypeIndex, java: &JvmPeers) -> Option<(Target, String)> {
    if let Some(ty) = index.longest_prefix(name) {
        return Some((Target::of(ty), ty.qualified_name.clone()));
    }
    if let Some((package, member)) = index.top_level_member(name) {
        let target = Target {
            package: crate::packages::package_id(package),
            file: None,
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
    facts: &mut LanguageFacts,
) {
    let target = import.target();
    if let Some(found) = import_target(import, index) {
        push_edge(file, found, import.line, &target, facts);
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
        Some(edge) => facts.edges.extend(edge),
        None => facts.unresolved.push(item),
    }
}

fn import_target(import: &Import, index: &TypeIndex) -> Option<Target> {
    if let Some(ty) = index.longest_prefix(&import.path) {
        let site = import
            .site
            .as_ref()
            .filter(|_| !import.wildcard && import.path == ty.qualified_name);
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
        file: None,
    })
}

/// The name alone, because Java and Kotlin share their packages.
fn package_name(id: &PackageId) -> &str {
    id.as_str().split_once(':').map_or("", |(_, name)| name)
}

fn push_edge(
    file: &PendingFile,
    target: Target,
    line: u32,
    raw_target: &str,
    facts: &mut LanguageFacts,
) {
    let from_package = file.package_id();
    if package_name(&target.package) == file.package {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package,
        from_file: file.path.clone(),
        to_package: target.package,
        to_file: target.file,
        line,
        raw_target: raw_target.to_string(),
        in_test: false,
        type_only: false,
    });
}

/// Look a supertype up, through any type aliases. The names are all that it can
/// stand for, up to the Kotlin type that was found.
fn resolve_supertype<'a>(
    file: &PendingFile,
    supertype: &Supertype,
    index: &'a TypeIndex,
    aliases: &Aliases<'_>,
) -> (Vec<String>, Option<&'a TypeFact>) {
    let (mut file, mut scope) = (file, supertype.scope.as_str());
    let mut name = supertype.name.as_str();
    let mut names = Vec::new();
    // Aliases that name each other in a circle do not compile.
    for _ in 0..=aliases.len() {
        let mut alias = None;
        for candidate in names_in_scope(file, scope, name) {
            if let Some(ty) = index.get(&candidate) {
                names.push(candidate);
                return (names, Some(ty));
            }
            alias = aliases.get(&candidate);
            if alias.is_some() {
                break;
            }
            names.push(candidate);
        }
        let Some((declaring, target)) = alias else {
            break;
        };
        (file, scope, name) = (declaring, declaring.package.as_str(), target);
    }
    (names, None)
}

/// The qualified names that `name` can stand for, in the order Kotlin tries them:
/// enclosing types, explicit imports, the package, then wildcard imports. An
/// explicit import hides what comes after it, also when it names a library.
fn names_in_scope(file: &PendingFile, scope: &str, name: &str) -> Vec<String> {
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
        return names;
    }
    names.push(qualify(&file.package, name));
    let wildcards = file.imports.iter().filter(|import| import.wildcard);
    names.extend(wildcards.map(|import| qualify(&import.path, name)));
    names.push(name.to_string());
    names
}
