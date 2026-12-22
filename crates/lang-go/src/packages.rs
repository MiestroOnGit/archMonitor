//! Directory packages.

use archmonitor_plugin_api::{slash_path, LanguageId, PackageFact, PackageId};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Packages by name. The name is the directory, or `.` for the project root.
#[derive(Default)]
pub(crate) struct Packages {
    by_name: BTreeMap<String, PackageFact>,
}

impl Packages {
    /// Add a file to its package and return the package name.
    ///
    /// Go allows `package store_test` beside `package store`. It is a package of
    /// its own that may import packages which import `store`, so counting it as
    /// `store` would report cycles that do not exist.
    ///
    /// The same goes for a generator that says `package main` in the directory of
    /// `store`. `dir_clause` is the package that the directory holds.
    pub(crate) fn add_file(&mut self, file: &Path, clause: &str, dir_clause: &str) -> String {
        let dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
        let is_external_test = clause.ends_with("_test") && is_test_file(file);
        let name = if is_external_test || clause != dir_clause {
            let suffix = if is_external_test { "test" } else { clause };
            let name = format!("{}_{suffix}", directory_name(&dir));
            self.by_name
                .entry(name.clone())
                .or_insert_with(|| package(&name, &dir, None));
            name
        } else {
            self.ensure_chain(&dir);
            directory_name(&dir)
        };
        if let Some(package) = self.by_name.get_mut(&name) {
            package.files.push(file.to_path_buf());
        }
        name
    }

    pub(crate) fn into_facts(self) -> Vec<PackageFact> {
        self.by_name.into_values().collect()
    }

    fn ensure_chain(&mut self, dir: &Path) {
        let parent = dir.parent();
        let parent_id = parent.map(|parent| package_id(&directory_name(parent)));
        let name = directory_name(dir);
        self.by_name
            .entry(name.clone())
            .or_insert_with(|| package(&name, dir, parent_id));
        if let Some(parent) = parent {
            self.ensure_chain(parent);
        }
    }
}

fn package(name: &str, dir: &Path, parent: Option<PackageId>) -> PackageFact {
    PackageFact {
        id: package_id(name),
        name: name.to_string(),
        language: LanguageId::go(),
        path: if dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            dir.to_path_buf()
        },
        parent,
        files: Vec::new(),
    }
}

pub(crate) fn package_id(name: &str) -> PackageId {
    PackageId::new(&LanguageId::go(), name)
}

pub(crate) fn directory_name(dir: &Path) -> String {
    let name = slash_path(dir);
    if name.is_empty() {
        ".".into()
    } else {
        name
    }
}

fn is_test_file(file: &Path) -> bool {
    file.file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.ends_with("_test"))
}
