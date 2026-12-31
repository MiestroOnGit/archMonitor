//! Directory packages for TypeScript source files.

use archmonitor_plugin_api::{LanguageId, PackageFact, PackageId, SourceFile};
use extract_common::ecma::{package_name, parent_dir};
use std::collections::BTreeMap;
use std::path::Path;

pub fn collect_packages(
    files: &[SourceFile],
    language: &LanguageId,
) -> BTreeMap<String, PackageFact> {
    let mut packages = BTreeMap::new();
    for file in files {
        let dir = parent_dir(&file.relative_path);
        ensure_package_chain(&mut packages, language, &dir);
        if let Some(package) = packages.get_mut(&package_name(&dir)) {
            if !package.files.contains(&file.relative_path) {
                package.files.push(file.relative_path.clone());
            }
        }
    }
    packages
}

fn ensure_package_chain(
    packages: &mut BTreeMap<String, PackageFact>,
    language: &LanguageId,
    dir: &Path,
) {
    let mut current = dir.to_path_buf();
    loop {
        let name = package_name(&current);
        packages
            .entry(name.clone())
            .or_insert_with(|| new_package(language, &current, &name));
        if name == "." {
            break;
        }
        current = parent_dir(&current);
    }
}

fn new_package(language: &LanguageId, current: &Path, name: &str) -> PackageFact {
    let parent = if name == "." {
        None
    } else {
        Some(PackageId::new(
            language,
            &package_name(&parent_dir(current)),
        ))
    };
    PackageFact {
        id: PackageId::new(language, name),
        name: name.to_string(),
        language: language.clone(),
        path: if name == "." {
            std::path::PathBuf::from(".")
        } else {
            current.to_path_buf()
        },
        parent,
        files: Vec::new(),
    }
}
