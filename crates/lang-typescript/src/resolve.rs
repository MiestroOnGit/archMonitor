//! Resolve TypeScript imports, aliases, and implementation targets.

use crate::contracts::{resolve_implementations, ImplementationInputs};
use crate::injections::PLAIN_TYPES;
use crate::paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    FileIndex, TS_EXTENSIONS, TS_INDEX_FILES,
};
use crate::pending::{PendingFacts, PendingImport};
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, SourceLinks,
    UnresolvedDependency,
};
use extract_common::ecma::{Aliases, ConfigReader};
use std::collections::HashMap;
use std::path::PathBuf;

const CONFIG_NAMES: &[&str] = &["tsconfig.json", "jsconfig.json"];

pub fn resolve_pending(
    cx: &ExtractContext,
    language: &LanguageId,
    pending: PendingFacts,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = pending.packages.into_values().collect();
    facts.types = pending.types;
    facts.injections = pending.injections;
    pending
        .data_types
        .drop_indexed(&PLAIN_TYPES, facts, links, &pending.injection_sites);

    let index = FileIndex::new(&cx.files);
    let mut configs = ConfigReader::new(&cx.project_root, CONFIG_NAMES);
    let mut resolved_imports: HashMap<(PathBuf, String), PathBuf> = HashMap::new();

    for import in pending.imports {
        match resolve_specifier(&index, &mut configs, &import, links) {
            ResolveResult::Project(target) => {
                resolved_imports.insert(
                    (import.from_file.clone(), import.specifier.clone()),
                    target.clone(),
                );
                facts.edges.push(EdgeFact {
                    from_package: import.from_package,
                    from_file: import.from_file,
                    to_package: PackageId::new(
                        index.language_of(&target).unwrap_or(language),
                        &package_name(&parent_dir(&target)),
                    ),
                    to_file: Some(target),
                    line: import.line,
                    raw_target: import.specifier,
                    in_test: false,
                    type_only: import.type_only,
                });
            }
            ResolveResult::External => facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package),
                from_file: import.from_file,
                line: import.line,
                target: import.specifier,
                external: true,
                in_test: false,
            }),
            ResolveResult::Unresolved => facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package),
                from_file: import.from_file,
                line: import.line,
                target: import.specifier,
                external: false,
                in_test: false,
            }),
        }
    }

    let inputs = ImplementationInputs {
        bindings: &pending.bindings,
        resolved_imports: &resolved_imports,
        pending: &pending.implementations,
        shapes: &pending.interfaces,
        declarations: &pending.declarations,
        links,
    };
    resolve_implementations(&inputs, facts);
}

enum ResolveResult {
    Project(PathBuf),
    External,
    Unresolved,
}

fn resolve_specifier(
    index: &FileIndex,
    configs: &mut ConfigReader,
    import: &PendingImport,
    links: Option<&dyn SourceLinks>,
) -> ResolveResult {
    let missing = |fallback| {
        links
            .zip(import.site.as_ref())
            .and_then(|(links, site)| links.module_file(site))
            .filter(|path| index.contains(path))
            .map_or(fallback, ResolveResult::Project)
    };
    if is_relative_specifier(&import.specifier) {
        let joined = parent_dir(&import.from_file).join(&import.specifier);
        return match index.resolve_module(&normalize_rel(&joined), TS_EXTENSIONS, TS_INDEX_FILES) {
            Some(path) => ResolveResult::Project(path),
            None => missing(ResolveResult::Unresolved),
        };
    }

    let aliases = configs.aliases_for(&import.from_file);
    if let Some(path) = resolve_alias(&import.specifier, aliases, index) {
        return ResolveResult::Project(path);
    }

    if aliases.defines(&import.specifier) {
        return missing(ResolveResult::Unresolved);
    }

    // package.json can map a private subpath to a project file or to a library.
    if import.specifier.starts_with('#') {
        return missing(ResolveResult::External);
    }

    if looks_like_framework_alias(&import.specifier)
        || (!import.specifier.contains('/') && !import.specifier.starts_with('.'))
        || import.specifier.starts_with('@')
        || is_package_subpath(&import.specifier)
    {
        return ResolveResult::External;
    }

    missing(ResolveResult::Unresolved)
}

fn resolve_alias(specifier: &str, aliases: &Aliases, index: &FileIndex) -> Option<PathBuf> {
    let mut candidates = aliases.candidates(specifier).into_iter();
    candidates.find_map(|candidate| index.resolve_module(&candidate, TS_EXTENSIONS, TS_INDEX_FILES))
}

fn is_package_subpath(specifier: &str) -> bool {
    specifier.contains('/') && !specifier.starts_with('.') && !specifier.starts_with('$')
}
