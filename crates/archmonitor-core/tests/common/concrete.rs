use archmonitor_core::{ArchGraph, GraphType};
use archmonitor_plugin_api::{LanguageId, PackageId, TypeId, TypeKind};
use std::path::PathBuf;

pub fn graph_type(
    language: &LanguageId,
    package: &str,
    file: &str,
    name: &str,
    line: u32,
    kind: TypeKind,
) -> GraphType {
    GraphType {
        id: TypeId::new(language, file, name, line),
        name: name.into(),
        qualified_name: name.into(),
        package_id: PackageId::new(language, package),
        language: language.clone(),
        file: PathBuf::from(file),
        line,
        kind,
        parent_type: None,
        is_contract: false,
        is_concrete: true,
        is_nested: false,
        nested_in_function: false,
        is_static_nested: false,
    }
}

pub fn insert_type(graph: &mut ArchGraph, ty: GraphType) {
    graph.types.insert(ty.id.clone(), ty);
}
