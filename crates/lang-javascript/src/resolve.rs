//! Resolve JavaScript imports, aliases, and CommonJS requires.

use crate::extract::{PendingFacts, PendingImport};
use crate::paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    FileIndex, JS_EXTENSIONS, JS_INDEX_FILES,
};
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, SourceLinks,
    UnresolvedDependency,
};
use extract_common::ecma::{Aliases, ConfigReader};
use std::path::PathBuf;

const CONFIG_NAMES: &[&str] = &["jsconfig.json", "tsconfig.json"];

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

    let index = FileIndex::new(&cx.files);
    let mut configs = ConfigReader::new(&cx.project_root, CONFIG_NAMES);
    for import in pending.imports {
        match resolve_specifier(&index, &mut configs, &import, links) {
            ResolveResult::Project(target) => facts.edges.push(EdgeFact {
                from_package: import.from_package,
                from_file: import.site.file,
                to_package: PackageId::new(
                    index.language_of(&target).unwrap_or(language),
                    &package_name(&parent_dir(&target)),
                ),
                to_file: Some(target),
                line: import.line,
                raw_target: import.specifier,
                in_test: false,
                type_only: false,
            }),
            ResolveResult::External => facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package),
                from_file: import.site.file,
                line: import.line,
                target: import.specifier,
                external: true,
                in_test: false,
            }),
            ResolveResult::Unresolved => facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package),
                from_file: import.site.file,
                line: import.line,
                target: import.specifier,
                external: false,
                in_test: false,
            }),
        }
    }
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
            .and_then(|links| links.module_file(&import.site))
            .filter(|path| index.contains(path))
            .map_or(fallback, ResolveResult::Project)
    };
    if is_relative_specifier(&import.specifier) {
        let joined = parent_dir(&import.site.file).join(&import.specifier);
        return match index.resolve_module(&normalize_rel(&joined), JS_EXTENSIONS, JS_INDEX_FILES) {
            Some(path) => ResolveResult::Project(path),
            None => missing(ResolveResult::Unresolved),
        };
    }

    let aliases = configs.aliases_for(&import.site.file);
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
    candidates.find_map(|candidate| index.resolve_module(&candidate, JS_EXTENSIONS, JS_INDEX_FILES))
}

fn is_package_subpath(specifier: &str) -> bool {
    specifier.contains('/') && !specifier.starts_with('.') && !specifier.starts_with('$')
}
