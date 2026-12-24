//! Name a package that does not exist yet as its language would, from its place
//! among those that do.

use crate::graph::{ArchGraph, GraphPackage};
use archmonitor_plugin_api::{slash_path, LanguageId, PackageId};
use std::path::{Path, PathBuf};

/// Languages whose code declares the package name. The others take it from the path.
const DOTTED: &[&str] = &["java", "kotlin", "csharp"];

/// Files that stand for the module of their directory.
const MODULE_FILES: &[&str] = &["mod.rs", "lib.rs", "main.rs"];

/// The package at `place`, which is a directory, or a file in Rust.
pub(super) fn package_at(graph: &ArchGraph, place: &Path, language: LanguageId) -> GraphPackage {
    let packages = graph.packages.values();
    let packages: Vec<_> = packages.filter(|it| it.language == language).collect();
    let name = match language.as_str() {
        "rust" => module_name(&packages, &module_path(place)),
        id if DOTTED.contains(&id) => dotted_name(&packages, place),
        _ => None,
    };
    let name = name.unwrap_or_else(|| slash_path(place));
    let id = PackageId::new(&language, &name);
    if let Some(package) = graph.packages.get(&id) {
        return package.clone();
    }
    let parent = packages.iter().filter(|it| contains(it, &name));
    let parent = parent.max_by_key(|package| package.name.len());
    GraphPackage {
        id,
        parent: parent.map(|package| package.id.clone()),
        name,
        language,
        path: place.to_path_buf(),
        children: Vec::new(),
        files: Vec::new(),
    }
}

fn contains(package: &GraphPackage, name: &str) -> bool {
    let below = name.strip_prefix(package.name.as_str());
    package.name == "." || below.is_some_and(|below| below.starts_with(['/', '.', ':']))
}

/// The name of the closest package above `directory`, and the directories between.
fn dotted_name(packages: &[&GraphPackage], directory: &Path) -> Option<String> {
    let with_rest = |start: &str, above: &Path| {
        let rest = slash_path(directory.strip_prefix(above).ok()?).replace('/', ".");
        let parts = [start, &rest].into_iter().filter(|part| !part.is_empty());
        Some(parts.collect::<Vec<_>>().join("."))
    };
    for above in directory.ancestors() {
        let here = packages.iter().filter(|package| is_in(package, above));
        if let Some(package) = here.min_by_key(|package| package.name.len()) {
            return with_rest(&package.name, above);
        }
    }
    let roots = packages.iter().filter_map(|package| source_root(package));
    let roots = roots.filter(|root| directory.starts_with(root) && directory != root);
    let root = roots.max_by_key(|root| root.as_os_str().len())?;
    with_rest("", &root)
}

fn is_in(package: &GraphPackage, directory: &Path) -> bool {
    let mut files = package.files.iter();
    package.path == directory || files.any(|file| file.parent() == Some(directory))
}

/// `src/main/java`, where the package `com.x` is in `src/main/java/com/x`.
fn source_root(package: &GraphPackage) -> Option<PathBuf> {
    let name = package.name.replace('.', "/");
    let depth = Path::new(&name).components().count();
    let is_below = package.path.ends_with(&name);
    let root = package.path.ancestors().nth(depth).filter(|_| is_below);
    root.map(Path::to_path_buf)
}

/// `src/api` for `src/api.rs` and for `src/api/mod.rs`.
fn module_path(file: &Path) -> PathBuf {
    let name = file.file_name().and_then(|name| name.to_str());
    if name.is_some_and(|name| MODULE_FILES.contains(&name)) {
        file.parent().unwrap_or(file).to_path_buf()
    } else if file.extension().is_some_and(|extension| extension == "rs") {
        file.with_extension("")
    } else {
        file.to_path_buf()
    }
}

fn module_name(packages: &[&GraphPackage], module: &Path) -> Option<String> {
    // A file can hold modules of its own, whose names are longer. A library comes
    // before the binary beside it.
    let order = |package: &&&GraphPackage| {
        let depth = package.name.matches("::").count();
        (depth, package.path.ends_with("main.rs"))
    };
    let here = packages
        .iter()
        .filter(|package| module_path(&package.path) == module);
    if let Some(package) = here.min_by_key(order) {
        return Some(package.name.clone());
    }
    let own_name = module.file_name()?.to_str()?;
    let directory = module.parent()?;
    // Integration tests and binaries have no module above them in their directory.
    let mut siblings = packages.iter().filter_map(|package| {
        let path = module_path(&package.path);
        let stem = path.file_name()?.to_str()?;
        let before = package.name.strip_suffix(stem)?;
        let is_sibling = path.parent() == Some(directory);
        let is_whole = before.is_empty() || before.ends_with("::");
        (is_sibling && is_whole).then_some(before)
    });
    if let Some(before) = siblings.next() {
        return Some(format!("{before}{own_name}"));
    }
    let above = module_name(packages, directory)?;
    Some(format!("{above}::{own_name}"))
}
