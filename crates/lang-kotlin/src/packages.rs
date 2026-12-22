//! Packages named by `package` headers.

use archmonitor_plugin_api::{LanguageFacts, LanguageId, PackageFact, PackageId};
use std::path::{Path, PathBuf};

pub(crate) fn package_id(name: &str) -> PackageId {
    PackageId::new(&LanguageId::kotlin(), name)
}

pub(crate) fn add_file(facts: &mut LanguageFacts, package: &str, file: &Path) {
    let mut dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut current = package.to_string();
    loop {
        let parent = parent_name(&current);
        let fact = ensure_package(facts, &current, &dir, parent.as_deref());
        if current == package {
            fact.files.push(file.to_path_buf());
            // The first file may have been a child package further down.
            if fact.files.len() == 1 {
                fact.path = shown_path(&dir);
            }
        }
        let Some(parent) = parent else {
            break;
        };
        // Kotlin lets a project leave out the directories of its common prefix,
        // so only step up while the directory follows the package name.
        let segment = current.rsplit('.').next().unwrap_or(&current);
        if dir.file_name().is_some_and(|name| name == segment) {
            dir.pop();
        }
        current = parent;
    }
}

fn ensure_package<'a>(
    facts: &'a mut LanguageFacts,
    name: &str,
    dir: &Path,
    parent: Option<&str>,
) -> &'a mut PackageFact {
    let id = package_id(name);
    let index = match facts.packages.iter().position(|item| item.id == id) {
        Some(index) => index,
        None => {
            facts.packages.push(PackageFact {
                id,
                name: name.to_string(),
                language: LanguageId::kotlin(),
                path: shown_path(dir),
                parent: parent.map(package_id),
                files: Vec::new(),
            });
            facts.packages.len() - 1
        }
    };
    &mut facts.packages[index]
}

fn parent_name(package: &str) -> Option<String> {
    package
        .rsplit_once('.')
        .map(|(parent, _)| parent.to_string())
}

fn shown_path(dir: &Path) -> PathBuf {
    if dir.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        dir.to_path_buf()
    }
}
