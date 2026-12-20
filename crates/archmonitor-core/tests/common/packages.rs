use archmonitor_core::{ArchGraph, GraphPackage};
use archmonitor_plugin_api::{LanguageId, PackageId};
use std::path::PathBuf;

fn pkg_id(language: &LanguageId, name: &str) -> PackageId {
    PackageId::new(language, name)
}

pub fn package(
    language: &LanguageId,
    name: &str,
    path: &str,
    parent: Option<PackageId>,
    files: &[&str],
) -> GraphPackage {
    GraphPackage {
        id: pkg_id(language, name),
        name: name.into(),
        language: language.clone(),
        path: PathBuf::from(path),
        parent,
        children: Vec::new(),
        files: files.iter().map(PathBuf::from).collect(),
    }
}

pub fn insert_package(graph: &mut ArchGraph, package: GraphPackage) {
    graph.packages.insert(package.id.clone(), package);
}
