use archmonitor_core::{ArchGraph, GraphType};
use archmonitor_plugin_api::{LanguageId, PackageId, TypeId, TypeKind};
use std::path::PathBuf;

fn type_id(language: &LanguageId, file: &str, name: &str, line: u32) -> TypeId {
    TypeId::new(language, file, name, line)
}

#[derive(Clone, Copy)]
pub enum TypeRole {
    Contract,
    Concrete,
    Neither,
}

pub fn graph_type(
    language: &LanguageId,
    package: &str,
    file: &str,
    name: &str,
    line: u32,
    kind: TypeKind,
    role: TypeRole,
) -> GraphType {
    let (is_contract, is_concrete) = match role {
        TypeRole::Contract => (true, false),
        TypeRole::Concrete => (false, true),
        TypeRole::Neither => (false, false),
    };
    GraphType {
        id: type_id(language, file, name, line),
        name: name.into(),
        qualified_name: name.into(),
        package_id: PackageId::new(language, package),
        language: language.clone(),
        file: PathBuf::from(file),
        line,
        kind,
        parent_type: None,
        is_contract,
        is_concrete,
        is_nested: false,
        nested_in_function: false,
        is_static_nested: false,
    }
}

pub fn insert_type(graph: &mut ArchGraph, ty: GraphType) {
    graph.types.insert(ty.id.clone(), ty);
}
