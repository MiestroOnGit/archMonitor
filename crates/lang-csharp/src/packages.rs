use crate::syntax::parent_package_name;
use archmonitor_plugin_api::{LanguageFacts, LanguageId, PackageFact, PackageId};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub(crate) fn ensure_package_chain(facts: &mut LanguageFacts, package: &str, file: &Path) {
    let mut dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut current = package.to_string();
    loop {
        ensure_package(facts, &current, &dir, (current == package).then_some(file));
        let Some(parent) = parent_package_name(&current) else {
            break;
        };
        // The root namespace of a project often has no directory, or one such as
        // `Acme.Shop`, so only step up while the directory follows the namespace.
        let segment = current.rsplit('.').next().unwrap_or(&current);
        let follows = |name: &OsStr| name == segment || name == current.as_str();
        if dir.file_name().is_some_and(follows) {
            dir.pop();
        }
        current = parent;
    }
}

/// `file` is the file that declares the package itself, not a child of it.
fn ensure_package(facts: &mut LanguageFacts, package: &str, dir: &Path, file: Option<&Path>) {
    let id = PackageId::new(&LanguageId::csharp(), package);
    if let Some(existing) = facts.packages.iter_mut().find(|item| item.id == id) {
        if let Some(file) = file {
            add_file(existing, dir, file);
        }
        return;
    }

    facts.packages.push(PackageFact {
        id,
        name: package.to_string(),
        language: LanguageId::csharp(),
        path: shown_path(dir),
        parent: parent_package_name(package)
            .map(|parent| PackageId::new(&LanguageId::csharp(), &parent)),
        files: file.map(Path::to_path_buf).into_iter().collect(),
    });
}

fn add_file(existing: &mut PackageFact, dir: &Path, file: &Path) {
    // Until now, only child packages may have been seen.
    if existing.files.is_empty() {
        existing.path = shown_path(dir);
    }
    if !existing.files.iter().any(|path| path == file) {
        existing.files.push(file.to_path_buf());
    }
}

fn shown_path(dir: &Path) -> PathBuf {
    if dir.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        dir.to_path_buf()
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
        // Files in subdirectories often keep the namespace of the directory above.
        let directories = package.files.iter().filter_map(|file| file.parent());
        if let Some(top) = directories.min_by_key(|dir| dir.components().count()) {
            package.path = shown_path(top);
        }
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
