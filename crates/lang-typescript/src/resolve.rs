//! Resolve TypeScript imports, aliases, and implementation targets.

use crate::contracts::{resolve_implementations, ImplementationInputs};
use crate::injections::PLAIN_TYPES;
use crate::paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    FileIndex, TS_EXTENSIONS, TS_INDEX_FILES,
};
use crate::pending::{PendingFacts, PendingImport};
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, UnresolvedDependency,
};
use extract_common::ecma::{load_compiler_options, map_alias, CompilerOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const CONFIG_NAMES: &[&str] = &["tsconfig.json", "jsconfig.json"];

pub fn resolve_pending(
    cx: &ExtractContext,
    language: &LanguageId,
    pending: PendingFacts,
    facts: &mut LanguageFacts,
) {
    facts.packages = pending.packages.into_values().collect();
    facts.types = pending.types;
    facts.injections = pending.injections;
    pending.data_types.drop_collaborators(&PLAIN_TYPES, facts);

    let index = FileIndex::new(&cx.files);
    let mut resolved_imports: HashMap<(PathBuf, String), PathBuf> = HashMap::new();

    for import in pending.imports {
        match resolve_specifier(cx, &index, &import) {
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
    };
    resolve_implementations(&inputs, facts);
}

enum ResolveResult {
    Project(PathBuf),
    External,
    Unresolved,
}

fn resolve_specifier(
    cx: &ExtractContext,
    index: &FileIndex,
    import: &PendingImport,
) -> ResolveResult {
    if is_relative_specifier(&import.specifier) {
        let joined = parent_dir(&import.from_file).join(&import.specifier);
        return match index.resolve_module(&normalize_rel(&joined), TS_EXTENSIONS, TS_INDEX_FILES) {
            Some(path) => ResolveResult::Project(path),
            None => ResolveResult::Unresolved,
        };
    }

    let options = load_compiler_options(&cx.project_root, &import.from_file, CONFIG_NAMES);
    if let Some(path) = resolve_alias(&import.specifier, &options, &cx.project_root, index) {
        return ResolveResult::Project(path);
    }

    if matched_project_alias(&import.specifier, &options) {
        return ResolveResult::Unresolved;
    }

    if looks_like_framework_alias(&import.specifier)
        || (!import.specifier.contains('/') && !import.specifier.starts_with('.'))
        || import.specifier.starts_with('@')
        || is_package_subpath(&import.specifier)
    {
        return ResolveResult::External;
    }

    ResolveResult::Unresolved
}

fn resolve_alias(
    specifier: &str,
    options: &CompilerOptions,
    project_root: &Path,
    index: &FileIndex,
) -> Option<PathBuf> {
    for candidate in map_alias(specifier, options, project_root) {
        if let Some(path) = index.resolve_module(&candidate, TS_EXTENSIONS, TS_INDEX_FILES) {
            return Some(path);
        }
    }
    None
}

fn matched_project_alias(specifier: &str, options: &CompilerOptions) -> bool {
    options.paths.keys().any(|pattern| {
        if let Some((prefix, suffix)) = pattern.split_once('*') {
            specifier.starts_with(prefix) && specifier.ends_with(suffix)
        } else {
            pattern == specifier
        }
    })
}

fn is_package_subpath(specifier: &str) -> bool {
    specifier.contains('/') && !specifier.starts_with('.') && !specifier.starts_with('$')
}
