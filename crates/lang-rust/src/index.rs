use archmonitor_plugin_api::{LanguageId, PackageFact, PackageId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ModuleInfo {
    pub name: String,
    pub parent: Option<String>,
    pub path: PathBuf,
    pub files: BTreeSet<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct FileModule {
    pub module: String,
}

#[derive(Clone, Debug)]
pub struct ModEdge {
    pub from_module: String,
    pub from_file: PathBuf,
    pub child_module: String,
    pub child_file: Option<PathBuf>,
    pub line: u32,
    pub raw_target: String,
    /// Whether attributes in `from_file` limit the `mod` to test builds.
    pub gated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ModuleIndex {
    pub modules: BTreeMap<String, ModuleInfo>,
    pub files: BTreeMap<PathBuf, FileModule>,
    pub crate_names: BTreeSet<String>,
    pub crate_roots: BTreeMap<String, String>,
    pub mod_edges: Vec<ModEdge>,
    /// Files that only test builds compile, because each `mod` that leads to them is gated.
    pub test_files: BTreeSet<PathBuf>,
    /// Modules of files that no `mod` names, so that no target is known to hold them.
    pub unowned: BTreeSet<String>,
}

impl ModuleIndex {
    pub fn package_id(name: &str) -> PackageId {
        PackageId::new(&LanguageId::rust(), name)
    }

    pub fn ensure_module(
        &mut self,
        name: &str,
        parent: Option<String>,
        path: PathBuf,
        file: Option<&Path>,
    ) {
        let entry = self
            .modules
            .entry(name.to_string())
            .or_insert_with(|| ModuleInfo {
                name: name.to_string(),
                parent: parent.clone(),
                path: path.clone(),
                files: BTreeSet::new(),
            });
        if entry.parent.is_none() {
            entry.parent = parent;
        }
        if let Some(file) = file {
            entry.files.insert(file.to_path_buf());
        }
    }

    pub fn assign_file(&mut self, file: &Path, module: &str) {
        self.files.insert(
            file.to_path_buf(),
            FileModule {
                module: module.to_string(),
            },
        );
        if let Some(info) = self.modules.get_mut(module) {
            info.files.insert(file.to_path_buf());
        }
    }

    /// The root module of the crate that holds `module`. A binary beside a
    /// library of its name is `foo::bin::foo`, so this is not always the first
    /// name of `module`. It still is below a file that no `mod` names.
    pub fn crate_root_of<'a>(&self, module: &'a str) -> &'a str {
        let first_name = module.split("::").next().unwrap_or(module);
        let mut candidate = module;
        while !self.crate_roots.contains_key(candidate) {
            let parent = candidate.rsplit_once("::").map(|(parent, _)| parent);
            match parent.filter(|_| !self.unowned.contains(candidate)) {
                Some(parent) => candidate = parent,
                None => return first_name,
            }
        }
        candidate
    }

    pub fn is_test_file(&self, file: &Path) -> bool {
        self.test_files.contains(file)
    }

    pub fn file_module(&self, file: &Path) -> Option<&FileModule> {
        self.files.get(file)
    }

    pub fn package_facts(&self) -> Vec<PackageFact> {
        self.modules
            .values()
            .map(|module| PackageFact {
                id: Self::package_id(&module.name),
                name: module.name.clone(),
                language: LanguageId::rust(),
                path: module.path.clone(),
                parent: module
                    .parent
                    .as_ref()
                    .map(|parent| Self::package_id(parent)),
                files: module.files.iter().cloned().collect(),
            })
            .collect()
    }
}
