//! Resolve relative paths, config aliases and indexed module literals.

mod exports;

use super::paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    slash_path,
};
use super::workspace::{project_path, vendor, Packages};
use super::ConfigReader;
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, Site, SourceFile, SourceLinks,
    UnresolvedDependency,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const TS_EXTENSIONS: &[&str] = &["ts", "tsx", "d.ts", "js", "jsx", "mts", "cts", "mjs", "cjs"];
const TS_INDEX_FILES: &[&str] = &[
    "index.ts",
    "index.tsx",
    "index.d.ts",
    "index.js",
    "index.jsx",
    "index.mts",
    "index.cts",
];

const JS_EXTENSIONS: &[&str] = &["js", "jsx", "mjs", "cjs", "ts", "tsx", "d.ts", "mts", "cts"];
const JS_INDEX_FILES: &[&str] = &[
    "index.js",
    "index.jsx",
    "index.mjs",
    "index.cjs",
    "index.ts",
    "index.tsx",
];

#[derive(Clone, Debug)]
pub struct PendingImport {
    pub from_file: PathBuf,
    pub site: Option<Site>,
    pub from_package: PackageId,
    pub line: u32,
    pub specifier: String,
    /// The compiler drops the import, because it only names types.
    pub type_only: bool,
    pub require: bool,
}

pub fn resolve_imports(
    cx: &ExtractContext,
    language: &LanguageId,
    imports: Vec<PendingImport>,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    let (configs, extensions, index_files) = match language.as_str() {
        "javascript" => (
            &["jsconfig.json", "tsconfig.json"],
            JS_EXTENSIONS,
            JS_INDEX_FILES,
        ),
        _ => (
            &["tsconfig.json", "jsconfig.json"],
            TS_EXTENSIONS,
            TS_INDEX_FILES,
        ),
    };
    let mut configs = ConfigReader::new(&cx.project_root, configs);
    let index = FileIndex::new(&cx.files, extensions, index_files);
    let packages = Packages::load(cx);
    for import in imports {
        if import.type_only {
            if let Some((links, site)) = links.zip(import.site.as_ref()) {
                links.type_only_import(site);
            }
        }
        let found = resolve_specifier(&index, &mut configs, &import, links, &packages);
        let resolved =
            exports::resolve(&index, &packages, &import, found, &mut facts.import_access);
        if import.type_only && matches!(resolved, ResolveResult::External) {
            facts.type_only_external.push((
                import.from_file.clone(),
                import.line,
                import.specifier.clone(),
            ));
        }
        match resolved {
            ResolveResult::Project(target) => facts.edges.push(EdgeFact {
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
            }),
            missing => facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package),
                from_file: import.from_file,
                line: import.line,
                target: import.specifier,
                external: matches!(missing, ResolveResult::External),
                in_test: false,
            }),
        }
    }
    facts.npm_packages = packages.manifests;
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
    packages: &Packages,
) -> ResolveResult {
    let missing = |fallback, local| {
        links
            .zip(import.site.as_ref())
            .and_then(|(links, site)| {
                let target = if local {
                    links.project_module(site)
                } else {
                    links.module_file(site)
                }?;
                index.checked_target(links, site, target)
            })
            .map_or(fallback, ResolveResult::Project)
    };
    let aliases = configs.aliases_for(&import.from_file);
    let query = links.zip(import.site.as_ref());
    if is_relative_specifier(&import.specifier) {
        let joined = parent_dir(&import.from_file).join(&import.specifier);
        return match index.resolve_module(std::slice::from_ref(&joined), aliases, query) {
            Some(path) => ResolveResult::Project(path),
            None => missing(
                ResolveResult::Unresolved,
                project_path(&super::paths::without_dots(&joined)),
            ),
        };
    }

    if let Some(path) = index.resolve_module(&aliases.candidates(&import.specifier), aliases, query)
    {
        return ResolveResult::Project(path);
    }

    let defined = aliases.defines(&import.specifier);
    if defined && aliases.project_alias(&import.specifier) {
        return missing(ResolveResult::Unresolved, true);
    }
    let fallback = if defined {
        ResolveResult::Unresolved
    } else {
        ResolveResult::External
    };
    if import.specifier.starts_with('#') {
        let Some(mapping) = packages.private_import(&import.from_file, &import.specifier) else {
            return missing(fallback, false);
        };
        return private_import(index, packages, mapping, query)
            .map_or(fallback, ResolveResult::Project);
    }
    if defined {
        if packages
            .local_package(&import.from_file, &import.specifier)
            .is_some()
        {
            return local_package(index, packages, import, links)
                .map_or(fallback, ResolveResult::Project);
        }
        return missing(fallback, false);
    }

    if looks_like_package(&import.specifier) {
        return local_package(index, packages, import, links)
            .map_or(ResolveResult::External, ResolveResult::Project);
    }

    missing(
        ResolveResult::Unresolved,
        project_path(Path::new(&import.specifier)),
    )
}

fn private_import(
    index: &FileIndex,
    packages: &Packages,
    mapping: super::workspace::Mapping<'_>,
    query: Option<(&dyn SourceLinks, &Site)>,
) -> Option<PathBuf> {
    if mapping.roots.is_empty() {
        return None;
    }
    let (links, site) = query?;
    let target = if mapping.external {
        links.module_file(site)
    } else {
        links.project_module(site)
    }?;
    if !packages
        .owner(&target)
        .is_some_and(|root| mapping.roots.contains(root))
    {
        links.rejected(site);
        return None;
    }
    index.checked_target(links, site, target)
}

fn local_package(
    index: &FileIndex,
    packages: &Packages,
    import: &PendingImport,
    links: Option<&dyn SourceLinks>,
) -> Option<PathBuf> {
    let (links, site) = links.zip(import.site.as_ref())?;
    let owner = packages.local_package(&import.from_file, &import.specifier)?;
    let target = links.project_module(site)?;
    if packages.owner(&target) != Some(owner) {
        links.rejected(site);
        return None;
    }
    index.checked_target(links, site, target)
}

fn looks_like_package(specifier: &str) -> bool {
    looks_like_framework_alias(specifier) || !specifier.starts_with('.')
}
/// Every discovered file and the language it was assigned to.
#[derive(Clone, Debug)]
struct FileIndex {
    extensions: &'static [&'static str],
    index_files: &'static [&'static str],
    files: HashMap<String, LanguageId>,
}

impl FileIndex {
    fn new(
        files: &[SourceFile],
        extensions: &'static [&'static str],
        index_files: &'static [&'static str],
    ) -> Self {
        Self {
            extensions,
            index_files,
            files: files
                .iter()
                .map(|file| (slash_path(&file.relative_path), file.language.clone()))
                .collect(),
        }
    }

    fn checked_target(
        &self,
        links: &dyn SourceLinks,
        site: &Site,
        target: PathBuf,
    ) -> Option<PathBuf> {
        let language = self.language_of(&target).map(LanguageId::as_str);
        if !vendor(&target) && matches!(language, Some("typescript" | "javascript")) {
            Some(target)
        } else {
            links.rejected(site);
            None
        }
    }

    fn contains(&self, path: &Path) -> bool {
        self.files.contains_key(&slash_path(path))
    }

    /// TypeScript and JavaScript import each other, and package ids name the
    /// language, so an edge must point at the language of the target file.
    fn language_of(&self, path: &Path) -> Option<&LanguageId> {
        self.files.get(&slash_path(path))
    }

    // Keep source order as the fallback. Multiple extension, index and suffix
    // candidates can all be real files but only one is the compiler's target.
    fn resolve_module(
        &self,
        paths: &[PathBuf],
        aliases: &super::Aliases,
        query: Option<(&dyn SourceLinks, &Site)>,
    ) -> Option<PathBuf> {
        let matches = |suffix| {
            paths
                .iter()
                .flat_map(move |path| self.variants(path, suffix))
                .filter(|path| self.contains(path))
        };
        let mut plain = matches("");
        let first = plain.next()?;
        let Some((links, site)) = query else {
            return Some(first);
        };
        let alternatives: Vec<_> = plain
            .chain(aliases.suffixes().flat_map(matches))
            .filter(|p| p != &first)
            .collect();
        if alternatives.is_empty() {
            return Some(first);
        }
        if let Some(target) = links.project_module(site) {
            if target == first || alternatives.contains(&target) {
                return self.checked_target(links, site, target).or(Some(first));
            }
            links.rejected(site);
        }
        Some(first)
    }

    fn variants(&self, path: &Path, suffix: &str) -> Vec<PathBuf> {
        let normalized = normalize_rel(path);
        let path = slash_path(&normalized);
        let mut candidates = Vec::new();
        if suffix.is_empty() {
            candidates.push(normalized);
        } else if let Some((name, ext)) = path.rsplit_once('.') {
            if self.extensions.contains(&ext) {
                candidates.push(format!("{name}{suffix}.{ext}").into());
            }
        }
        // A dot need not be the extension. `./user.service` can name `user.service.ts`.
        for ext in self.extensions {
            candidates.push(format!("{path}{suffix}.{ext}").into());
        }
        if let Some((stem, extension)) = path.rsplit_once('.') {
            for ext in source_extensions(extension) {
                candidates.push(format!("{stem}{suffix}.{ext}").into());
            }
        }
        let directory = if path == "." { "" } else { &path };
        for name in self.index_files {
            let file = if suffix.is_empty() {
                Path::new(directory).join(name)
            } else {
                Path::new(directory).join(name.replacen("index", &format!("index{suffix}"), 1))
            };
            candidates.push(file);
        }
        candidates
    }
}

/// A specifier may name the compiled file, such as `./foo.js` for `./foo.ts`.
fn source_extensions(extension: &str) -> &'static [&'static str] {
    match extension {
        "js" => &["ts", "tsx", "d.ts"],
        "jsx" => &["tsx"],
        "mjs" => &["mts", "d.mts"],
        "cjs" => &["cts", "d.cts"],
        _ => &[],
    }
}
