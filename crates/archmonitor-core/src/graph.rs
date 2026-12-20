use archmonitor_plugin_api::{
    ImplementationFact, InjectionFact, LanguageFacts, LanguageId, PackageId, ParseDiagnostic,
    TypeId, TypeKind, UnresolvedDependency,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct ArchGraph {
    pub packages: BTreeMap<PackageId, GraphPackage>,
    pub types: BTreeMap<TypeId, GraphType>,
    pub edges: Vec<ResolvedEdge>,
    pub implementations: Vec<ImplementationFact>,
    pub injections: Vec<InjectionFact>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub diagnostics: Vec<ParseDiagnostic>,
}

#[derive(Clone, Debug)]
pub struct GraphPackage {
    pub id: PackageId,
    pub name: String,
    pub language: LanguageId,
    pub path: PathBuf,
    pub parent: Option<PackageId>,
    pub children: Vec<PackageId>,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct GraphType {
    pub id: TypeId,
    pub name: String,
    pub qualified_name: String,
    pub package_id: PackageId,
    pub language: LanguageId,
    pub file: PathBuf,
    pub line: u32,
    pub kind: TypeKind,
    pub parent_type: Option<TypeId>,
    pub is_contract: bool,
    pub is_concrete: bool,
    pub is_nested: bool,
    pub nested_in_function: bool,
    pub is_static_nested: bool,
}

#[derive(Clone, Debug)]
pub struct ResolvedEdge {
    pub from_package: PackageId,
    pub from_file: PathBuf,
    pub to_package: PackageId,
    pub to_file: Option<PathBuf>,
    pub line: u32,
    pub raw_target: String,
}

/// Merge resolved frontend facts into one language-neutral graph.
pub fn merge_graph(facts: &[LanguageFacts]) -> ArchGraph {
    let mut graph = ArchGraph::default();
    for item in facts {
        graph.diagnostics.extend(item.diagnostics.clone());
        graph.unresolved.extend(item.unresolved.clone());
        graph.implementations.extend(item.implementations.clone());
        graph.injections.extend(item.injections.clone());
        for package in &item.packages {
            match graph.packages.get_mut(&package.id) {
                Some(existing) => {
                    if existing.name.is_empty() {
                        existing.name = package.name.clone();
                    }
                    if existing.path.as_os_str().is_empty() {
                        existing.path = package.path.clone();
                    }
                    if existing.parent.is_none() {
                        existing.parent = package.parent.clone();
                    }
                    for file in &package.files {
                        if !existing.files.contains(file) {
                            existing.files.push(file.clone());
                        }
                    }
                }
                None => {
                    graph.packages.insert(
                        package.id.clone(),
                        GraphPackage {
                            id: package.id.clone(),
                            name: package.name.clone(),
                            language: package.language.clone(),
                            path: package.path.clone(),
                            parent: package.parent.clone(),
                            children: Vec::new(),
                            files: package.files.clone(),
                        },
                    );
                }
            }
        }
        for ty in &item.types {
            graph.types.insert(
                ty.id.clone(),
                GraphType {
                    id: ty.id.clone(),
                    name: ty.name.clone(),
                    qualified_name: ty.qualified_name.clone(),
                    package_id: ty.package_id.clone(),
                    language: item.language.clone(),
                    file: ty.file.clone(),
                    line: ty.line,
                    kind: ty.kind,
                    parent_type: ty.parent_type.clone(),
                    is_contract: ty.is_contract,
                    is_concrete: ty.is_concrete,
                    is_nested: ty.is_nested,
                    nested_in_function: ty.nested_in_function,
                    is_static_nested: ty.is_static_nested,
                },
            );
        }
        for edge in &item.edges {
            graph.edges.push(ResolvedEdge {
                from_package: edge.from_package.clone(),
                from_file: edge.from_file.clone(),
                to_package: edge.to_package.clone(),
                to_file: edge.to_file.clone(),
                line: edge.line,
                raw_target: edge.raw_target.clone(),
            });
        }
    }
    let parents: Vec<(PackageId, PackageId)> = graph
        .packages
        .values()
        .filter_map(|pkg| pkg.parent.clone().map(|parent| (parent, pkg.id.clone())))
        .collect();
    for (parent, child) in parents {
        if let Some(pkg) = graph.packages.get_mut(&parent) {
            if !pkg.children.contains(&child) {
                pkg.children.push(child);
            }
        }
    }
    for pkg in graph.packages.values_mut() {
        pkg.children.sort();
        pkg.files.sort();
    }
    graph
}
