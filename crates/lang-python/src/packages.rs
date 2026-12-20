use archmonitor_plugin_api::{slash_path, LanguageId, PackageFact, PackageId, SourceFile};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(crate) fn package_name_for_file(relative: &Path) -> String {
    let dir = relative.parent().unwrap_or_else(|| Path::new(""));
    if dir.as_os_str().is_empty() {
        ".".to_string()
    } else {
        slash_path(dir)
    }
}

pub(crate) fn package_id_for_file(relative: &Path) -> PackageId {
    PackageId::new(&LanguageId::python(), &package_name_for_file(relative))
}

pub(crate) fn build_directory_packages(
    language: LanguageId,
    files: &[SourceFile],
) -> Vec<PackageFact> {
    let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
    for file in files {
        ensure_package_chain(&mut packages, &language, file);
        let name = package_name_for_file(&file.relative_path);
        if let Some(package) = packages.get_mut(&name) {
            package.files.push(file.relative_path.clone());
        }
    }
    packages.into_values().collect()
}

fn ensure_package_chain(
    packages: &mut BTreeMap<String, PackageFact>,
    language: &LanguageId,
    file: &SourceFile,
) {
    let mut dir = file
        .relative_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    if dir.as_os_str().is_empty() {
        dir = PathBuf::from(".");
    }
    loop {
        insert_package(packages, language, &dir);
        if dir == Path::new(".") {
            break;
        }
        dir = parent_dir(&dir);
    }
}

fn insert_package(packages: &mut BTreeMap<String, PackageFact>, language: &LanguageId, dir: &Path) {
    let name = if dir == Path::new(".") {
        ".".to_string()
    } else {
        slash_path(dir)
    };
    packages.entry(name.clone()).or_insert_with(|| PackageFact {
        id: PackageId::new(language, &name),
        name: name.clone(),
        language: language.clone(),
        path: dir.to_path_buf(),
        parent: parent_package_id(language, dir),
        files: Vec::new(),
    });
}

fn parent_dir(dir: &Path) -> PathBuf {
    dir.parent()
        .map(Path::to_path_buf)
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn parent_package_id(language: &LanguageId, dir: &Path) -> Option<PackageId> {
    if dir == Path::new(".") {
        return None;
    }
    let parent = dir.parent().filter(|parent| !parent.as_os_str().is_empty());
    match parent {
        Some(parent) => Some(PackageId::new(language, &slash_path(parent))),
        None => Some(PackageId::new(language, ".")),
    }
}
