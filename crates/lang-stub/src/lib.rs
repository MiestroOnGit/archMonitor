//! Stub language used by the plugin guide. Directories are packages.

use archmonitor_plugin_api::{
    slash_path, ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    PackageFact, PackageId, SourceFile,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct StubFrontend;

impl LanguageFrontend for StubFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::stub()
    }

    fn file_extensions(&self) -> &[&str] {
        &["stub"]
    }

    fn extract(
        &self,
        _cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        let mut facts = LanguageFacts::new(LanguageId::stub());
        let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
        for file in files {
            let dir = package_dir(&file.relative_path);
            ensure_package_chain(&mut packages, &dir);
            if let Some(package) = packages.get_mut(&slash_path(&dir)) {
                package.files.push(file.relative_path.clone());
            }
        }
        facts.packages = packages.into_values().collect();
        Ok(facts)
    }
}

fn package_dir(relative: &Path) -> PathBuf {
    relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn ensure_package_chain(packages: &mut BTreeMap<String, PackageFact>, dir: &Path) {
    let mut current = dir.to_path_buf();
    loop {
        insert_package(packages, &current);
        if current == Path::new(".") {
            break;
        }
        current = parent_dir(&current);
    }
}

fn insert_package(packages: &mut BTreeMap<String, PackageFact>, dir: &Path) {
    let name = slash_path(dir);
    packages.entry(name.clone()).or_insert_with(|| PackageFact {
        id: PackageId::new(&LanguageId::stub(), &name),
        name,
        language: LanguageId::stub(),
        path: dir.to_path_buf(),
        parent: parent_id(dir),
        files: Vec::new(),
    });
}

fn parent_id(dir: &Path) -> Option<PackageId> {
    if dir == Path::new(".") {
        None
    } else {
        Some(PackageId::new(
            &LanguageId::stub(),
            &slash_path(&parent_dir(dir)),
        ))
    }
}

fn parent_dir(dir: &Path) -> PathBuf {
    dir.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}
