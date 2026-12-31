//! Resolve relative paths, config aliases and indexed module literals.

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
    let packages = links.map(|_| Packages::load(cx));
    for import in imports {
        match resolve_specifier(&index, &mut configs, &import, links, packages.as_ref()) {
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
    packages: Option<&Packages>,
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
    if is_relative_specifier(&import.specifier) {
        let joined = parent_dir(&import.from_file).join(&import.specifier);
        return match index.resolve_module(&joined) {
            Some(path) => ResolveResult::Project(path),
            None => missing(
                ResolveResult::Unresolved,
                project_path(&super::paths::without_dots(&joined)),
            ),
        };
    }

    let aliases = configs.aliases_for(&import.from_file);
    if let Some(path) = aliases
        .candidates(&import.specifier)
        .into_iter()
        .find_map(|path| index.resolve_module(&path))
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
        let private = packages.and_then(|p| p.private_import(&import.from_file, &import.specifier));
        return match private {
            Some(false) => fallback,
            _ => missing(fallback, private == Some(true)),
        };
    }
    if defined {
        if packages
            .and_then(|p| p.local_package(&import.from_file, &import.specifier))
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

fn local_package(
    index: &FileIndex,
    packages: Option<&Packages>,
    import: &PendingImport,
    links: Option<&dyn SourceLinks>,
) -> Option<PathBuf> {
    let (links, site) = links.zip(import.site.as_ref())?;
    let packages = packages?;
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

    fn resolve_module(&self, candidate: &Path) -> Option<PathBuf> {
        let normalized = normalize_rel(candidate);
        if self.contains(&normalized) {
            return Some(normalized);
        }
        let as_str = slash_path(&normalized);
        resolve_existing_module(self, &as_str, self.extensions, self.index_files)
    }
}

fn resolve_existing_module(
    index: &FileIndex,
    as_str: &str,
    extensions: &[&str],
    index_files: &[&str],
) -> Option<PathBuf> {
    // `./user.service` names `user.service.ts`, so a dot in the specifier does
    // not mean that the extension is already there.
    if let Some(found) = find_with_extensions(index, as_str, extensions) {
        return Some(found);
    }
    if let Some(found) = rewrite_js_import(index, as_str) {
        return Some(found);
    }
    resolve_index_file(index, as_str, index_files)
}

fn find_with_extensions(index: &FileIndex, as_str: &str, extensions: &[&str]) -> Option<PathBuf> {
    for ext in extensions {
        let with_ext = PathBuf::from(format!("{as_str}.{ext}"));
        if index.contains(&with_ext) {
            return Some(with_ext);
        }
    }
    None
}

/// A specifier may name the compiled file, such as `./foo.js` for `./foo.ts`.
fn rewrite_js_import(index: &FileIndex, as_str: &str) -> Option<PathBuf> {
    let (stem, extension) = as_str.rsplit_once('.')?;
    let sources: &[&str] = match extension {
        "js" => &["ts", "tsx", "d.ts"],
        "jsx" => &["tsx"],
        "mjs" => &["mts", "d.mts"],
        "cjs" => &["cts", "d.cts"],
        _ => return None,
    };
    find_with_extensions(index, stem, sources)
}

fn resolve_index_file(index: &FileIndex, as_str: &str, index_files: &[&str]) -> Option<PathBuf> {
    for name in index_files {
        let index_path = index_file_path(as_str, name);
        if index.contains(&index_path) {
            return Some(index_path);
        }
    }
    None
}

fn index_file_path(as_str: &str, index: &str) -> PathBuf {
    if as_str == "." {
        PathBuf::from(index)
    } else {
        PathBuf::from(format!("{as_str}/{index}"))
    }
}
