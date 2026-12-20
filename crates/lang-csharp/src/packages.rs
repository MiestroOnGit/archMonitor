use crate::syntax::parent_package_name;
use archmonitor_plugin_api::{slash_path, LanguageFacts, LanguageId, PackageFact, PackageId};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) fn ensure_package_chain(facts: &mut LanguageFacts, package: &str, file: &Path) {
    let mut current = package.to_string();
    loop {
        ensure_package(facts, &current, file, current == package);
        match parent_package_name(&current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
}

fn ensure_package(facts: &mut LanguageFacts, package: &str, file: &Path, owns_file: bool) {
    let id = PackageId::new(&LanguageId::csharp(), package);
    if let Some(existing) = facts.packages.iter_mut().find(|item| item.id == id) {
        update_existing_package(existing, package, file, owns_file);
        return;
    }

    facts.packages.push(PackageFact {
        id: id.clone(),
        name: package.to_string(),
        language: LanguageId::csharp(),
        path: package_path_for_file(package, file),
        parent: parent_package_name(package)
            .map(|parent| PackageId::new(&LanguageId::csharp(), &parent)),
        files: owned_files(owns_file, file),
    });
}

fn update_existing_package(
    existing: &mut PackageFact,
    package: &str,
    file: &Path,
    owns_file: bool,
) {
    if owns_file && !existing.files.iter().any(|path| path == file) {
        existing.files.push(file.to_path_buf());
    }
    if existing.path.as_os_str().is_empty() {
        existing.path = package_path_for_file(package, file);
    }
}

fn owned_files(owns_file: bool, file: &Path) -> Vec<PathBuf> {
    if owns_file {
        vec![file.to_path_buf()]
    } else {
        Vec::new()
    }
}

fn package_path_for_file(package: &str, file: &Path) -> PathBuf {
    let parent = file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    if package.is_empty() {
        return parent;
    }
    let suffix = package.replace('.', "/");
    let parent_slash = slash_path(&parent);
    if parent_slash.ends_with(&suffix) {
        parent
    } else {
        PathBuf::from(suffix)
    }
}

pub(crate) fn finalize_packages(facts: &mut LanguageFacts) {
    let mut by_id: BTreeMap<String, PackageFact> = BTreeMap::new();
    for package in facts.packages.drain(..) {
        merge_package(&mut by_id, package);
    }
    facts.packages = by_id.into_values().collect();
    for package in &mut facts.packages {
        package.files.sort();
        package.files.dedup();
    }
}

fn merge_package(by_id: &mut BTreeMap<String, PackageFact>, package: PackageFact) {
    by_id
        .entry(package.id.as_str().to_string())
        .and_modify(|existing| append_missing_files(existing, &package.files))
        .or_insert(package);
}

fn append_missing_files(existing: &mut PackageFact, files: &[PathBuf]) {
    for file in files {
        if !existing.files.iter().any(|path| path == file) {
            existing.files.push(file.clone());
        }
    }
}
