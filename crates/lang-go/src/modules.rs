//! Import paths, resolved through the `go.mod` files of the project.

use crate::collect::{Import, PendingFile};
use crate::packages::directory_name;
use archmonitor_plugin_api::{
    slash_path, LinkQuestion, LinkRequest, LinkUse, Site, SourceFile, SourceLinks,
};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) enum ImportTarget {
    /// Directory inside the project, whether or not it holds Go files.
    Directory(String),
    External,
}

pub(crate) struct Modules {
    /// Module path and its directory, longest path first.
    modules: Vec<(String, PathBuf)>,
}

impl Modules {
    pub(crate) fn load(project_root: &Path, files: &[SourceFile]) -> Self {
        let dirs: BTreeSet<&Path> = files
            .iter()
            .filter(|file| {
                file.relative_path
                    .extension()
                    .is_some_and(|ext| ext == "go")
            })
            .flat_map(|file| file.relative_path.ancestors().skip(1))
            .collect();
        let mut modules: Vec<(String, PathBuf)> = dirs
            .into_iter()
            .filter_map(|dir| Some((read_module(&project_root.join(dir))?, dir.to_path_buf())))
            .collect();
        if !modules.iter().any(|(_, dir)| dir.as_os_str().is_empty()) {
            modules.extend(enclosing_module(project_root).map(|path| (path, PathBuf::new())));
        }
        modules.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        Self { modules }
    }

    /// The import path of a directory, from the closest module around it.
    pub(crate) fn import_path(&self, dir: &Path) -> Option<String> {
        let around = self
            .modules
            .iter()
            .filter(|(_, root)| dir.starts_with(root));
        let (module, root) = around.max_by_key(|(_, root)| root.components().count())?;
        let below = slash_path(dir.strip_prefix(root).ok()?);
        Some(
            format!("{module}/{below}")
                .trim_end_matches('/')
                .to_string(),
        )
    }

    fn directories(&self, import: &str) -> Vec<String> {
        let mut dirs = Vec::new();
        let mut matched = None;
        for (module, dir) in &self.modules {
            if matched.is_some_and(|first| first != module) {
                break;
            }
            let Some(rest) = import.strip_prefix(module.as_str()) else {
                continue;
            };
            if rest.is_empty() || rest.starts_with('/') {
                matched = Some(module);
                dirs.push(trimmed_name(&dir.join(rest.trim_start_matches('/'))));
            }
        }
        dirs
    }
}

fn trimmed_name(dir: &Path) -> String {
    directory_name(dir).trim_end_matches('/').to_string()
}

/// The import path of a project that is a subdirectory of a module.
fn enclosing_module(project_root: &Path) -> Option<String> {
    let root = project_root.canonicalize().ok()?;
    let (module, dir) = root
        .ancestors()
        .skip(1)
        .find_map(|dir| Some((read_module(dir)?, dir)))?;
    let below = slash_path(root.strip_prefix(dir).ok()?);
    Some(format!("{module}/{below}"))
}

fn read_module(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("go.mod")).ok()?;
    text.lines().find_map(|line| {
        let line = line.split("//").next()?.trim();
        let rest = line.strip_prefix("module")?;
        let name = rest.starts_with([' ', '\t', '"']).then(|| rest.trim())?;
        Some(name.trim_matches('"').to_string())
    })
}

/// A package may have a declaration in every file. Only the package clause
/// itself identifies the package, never a type used through the import.
pub(crate) struct PackageSites(HashMap<Site, String>);

impl PackageSites {
    pub(crate) fn new(files: &[PendingFile]) -> Self {
        Self(
            files
                .iter()
                .filter_map(|file| Some((file.clause.clone()?, file.package.clone())))
                .collect(),
        )
    }

    pub(crate) fn resolve(
        &self,
        import: &Import,
        modules: &Modules,
        clauses: &HashMap<String, String>,
        links: Option<&dyn SourceLinks>,
    ) -> ImportTarget {
        let dirs = modules.directories(&import.path);
        let source = dirs
            .first()
            .cloned()
            .map_or(ImportTarget::External, ImportTarget::Directory);
        if import.path == "C" || matches!(dirs.as_slice(),[dir] if clauses.contains_key(dir)) {
            return source;
        }
        let Some(links) = links else { return source };
        let local = dirs.iter().any(|dir| clauses.contains_key(dir));
        let sites = links.parts(&import.site, LinkUse::Import, local);
        let Some(first) = sites.first() else {
            return source;
        };
        let same = self
            .0
            .get(first)
            .filter(|dir| sites.iter().all(|site| self.0.get(site) == Some(*dir)));
        if let Some(dir) = same.filter(|dir| !local || dirs.contains(dir)) {
            return ImportTarget::Directory(dir.clone());
        }
        let request = LinkRequest::new(
            &import.site,
            LinkUse::Import,
            LinkQuestion::Declarations,
            local,
        );
        links.finish(request, false);
        source
    }
}
