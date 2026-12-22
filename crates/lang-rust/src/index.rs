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
