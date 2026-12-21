//! Names that Java and Kotlin files of one project offer each other.

use archmonitor_plugin_api::{EdgeFact, LanguageId, PackageId, SourceFile, UnresolvedDependency};
use std::collections::HashMap;
use std::path::PathBuf;

/// Packages declared by files of the other JVM language.
pub struct JvmPeers {
    language: LanguageId,
    packages: HashMap<String, Vec<PathBuf>>,
}

impl JvmPeers {
    pub fn new(files: &[SourceFile], language: LanguageId) -> Self {
        let mut packages: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for file in files.iter().filter(|file| file.language == language) {
            let package = declared_package(&file.contents);
            let entry = packages.entry(package).or_default();
            entry.push(file.relative_path.clone());
        }
        Self { language, packages }
    }

    /// The edge for an import that names a package of the other language.
    ///
    /// Both languages may share one package. Such an import stays inside it, so
    /// it is dropped: `Some(None)` means resolved without an edge.
    pub fn resolve(&self, item: &UnresolvedDependency) -> Option<Option<EdgeFact>> {
        let (package, member) = self.split(item.target.trim_end_matches(".*"))?;
        let from_package = item.from_package.clone()?;
        let from_name = from_package.as_str().split_once(':')?.1;
        if from_name == package {
            return Some(None);
        }
        Some(Some(EdgeFact {
            to_package: PackageId::new(&self.language, package),
            to_file: self.file_named(package, member),
            from_package,
            from_file: item.from_file.clone(),
            line: item.line,
            raw_target: item.target.clone(),
        }))
    }

    /// Split a dotted name after its longest known package.
    fn split<'a>(&self, path: &'a str) -> Option<(&'a str, &'a str)> {
        let dots = path.rmatch_indices('.').map(|(dot, _)| dot);
        std::iter::once(path.len())
            .chain(dots)
            .map(|end| (&path[..end], path[end..].trim_start_matches('.')))
            .find(|(package, _)| self.packages.contains_key(*package))
    }

    /// A class usually has a file of its own name.
    fn file_named(&self, package: &str, member: &str) -> Option<PathBuf> {
        let class = member.split('.').next()?;
        let files = self.packages.get(package)?;
        files
            .iter()
            .find(|file| file.file_stem().is_some_and(|stem| stem == class))
            .cloned()
    }
}

fn declared_package(source: &str) -> String {
    source
        .lines()
        .find_map(|line| line.trim().strip_prefix("package "))
        .map(|name| name.split([';', '/']).next().unwrap_or(name))
        .map(|name| name.trim().to_string())
        .unwrap_or_default()
}
