//! Resolve imports, supertypes, and qualified names once every file is known.

use crate::collect::{Import, PendingFile};
use crate::index::TypeIndex;
use crate::syntax::qualify;
use crate::types::Supertype;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, ImplementationFact, LanguageFacts, LanguageId, PackageId, TypeFact,
    UnresolvedDependency,
};
use extract_common::JvmPeers;
use std::path::PathBuf;

pub(crate) fn resolve(cx: &ExtractContext, files: Vec<PendingFile>, facts: &mut LanguageFacts) {
    let index = TypeIndex::new(facts);
    let java = JvmPeers::new(&cx.files, LanguageId::java());
    for file in &files {
        for import in &file.imports {
            resolve_import(file, import, &index, &java, facts);
        }
        for reference in &file.references {
            if let Some(ty) = index.longest_prefix(&reference.name) {
                push_edge(
                    file,
                    Target::of(ty),
                    reference.line,
                    &ty.qualified_name,
                    facts,
                );
            }
        }
        for supertype in &file.supertypes {
            if let Some(contract) = resolve_supertype(file, supertype, &index) {
                facts.implementations.push(ImplementationFact {
                    implementor: supertype.implementor.clone(),
                    contract: contract.id.clone(),
                    file: file.path.clone(),
                    line: supertype.line,
                });
            }
        }
    }
}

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
    };
    match java.resolve(&item) {
        Some(edge) => facts.edges.extend(edge),
        None => facts.unresolved.push(item),
    }
}

fn import_target(import: &Import, index: &TypeIndex) -> Option<Target> {
    if let Some(ty) = index.longest_prefix(&import.path) {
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

fn push_edge(
    file: &PendingFile,
    target: Target,
    line: u32,
    raw_target: &str,
    facts: &mut LanguageFacts,
) {
    let from_package = file.package_id();
    if target.package == from_package {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package,
        from_file: file.path.clone(),
        to_package: target.package,
        to_file: target.file,
        line,
        raw_target: raw_target.to_string(),
    });
}

/// Look a name up the way Kotlin does: enclosing types, the package, explicit
/// imports, then wildcard imports.
fn resolve_supertype<'a>(
    file: &PendingFile,
    supertype: &Supertype,
    index: &'a TypeIndex,
) -> Option<&'a TypeFact> {
    let name = supertype.name.as_str();
    let mut scope = Some(supertype.scope.as_str());
    while let Some(outer) = scope {
        if let Some(ty) = index.get(&qualify(outer, name)) {
            return Some(ty);
        }
        scope = outer
            .rsplit_once('.')
            .map(|(outer, _)| outer)
            .filter(|outer| outer.len() >= file.package.len());
    }
    let (head, tail) = name.split_once('.').unwrap_or((name, ""));
    let imported = file.imports.iter().filter(|import| !import.wildcard);
    let explicit = imported
        .filter(|import| import.local_name() == head)
        .find_map(|import| index.get(qualify(&import.path, tail).trim_end_matches('.')));
    let wildcards = file.imports.iter().filter(|import| import.wildcard);
    explicit
        .or_else(|| {
            wildcards
                .map(|import| qualify(&import.path, name))
                .find_map(|candidate| index.get(&candidate))
        })
        .or_else(|| index.get(name))
}
