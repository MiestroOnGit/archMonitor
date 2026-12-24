//! The graph as the `graph` command prints it.

use crate::graph::ArchGraph;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub(super) struct GraphSnapshot {
    packages: Vec<PackageSnapshot>,
    types: Vec<TypeSnapshot>,
    edges: Vec<EdgeSnapshot>,
    implementations: Vec<archmonitor_plugin_api::ImplementationFact>,
    injections: Vec<archmonitor_plugin_api::InjectionFact>,
    unresolved: Vec<archmonitor_plugin_api::UnresolvedDependency>,
    diagnostics: Vec<archmonitor_plugin_api::ParseDiagnostic>,
}

#[derive(Serialize)]
struct PackageSnapshot {
    id: String,
    name: String,
    language: String,
    path: String,
    parent: Option<String>,
    children: Vec<String>,
    files: Vec<String>,
}

#[derive(Serialize)]
struct TypeSnapshot {
    id: String,
    name: String,
    qualified_name: String,
    package_id: String,
    language: String,
    file: String,
    line: u32,
    kind: archmonitor_plugin_api::TypeKind,
    parent_type: Option<String>,
    is_contract: bool,
    is_concrete: bool,
    is_nested: bool,
}

#[derive(Serialize)]
struct EdgeSnapshot {
    from_package: String,
    from_file: String,
    to_package: String,
    to_file: Option<String>,
    line: u32,
    raw_target: String,
}

impl GraphSnapshot {
    pub(super) fn from_graph(graph: &ArchGraph) -> Self {
        Self {
            packages: graph
                .packages
                .values()
                .map(|package| PackageSnapshot {
                    id: package.id.as_str().to_string(),
                    name: package.name.clone(),
                    language: package.language.as_str().to_string(),
                    path: slash(&package.path),
                    parent: package.parent.as_ref().map(|id| id.as_str().to_string()),
                    children: package
                        .children
                        .iter()
                        .map(|id| id.as_str().to_string())
                        .collect(),
                    files: package.files.iter().map(|path| slash(path)).collect(),
                })
                .collect(),
            types: graph
                .types
                .values()
                .map(|ty| TypeSnapshot {
                    id: ty.id.as_str().to_string(),
                    name: ty.name.clone(),
                    qualified_name: ty.qualified_name.clone(),
                    package_id: ty.package_id.as_str().to_string(),
                    language: ty.language.as_str().to_string(),
                    file: slash(&ty.file),
                    line: ty.line,
                    kind: ty.kind,
                    parent_type: ty.parent_type.as_ref().map(|id| id.as_str().to_string()),
                    is_contract: ty.is_contract,
                    is_concrete: ty.is_concrete,
                    is_nested: ty.is_nested,
                })
                .collect(),
            edges: graph
                .edges
                .iter()
                .map(|edge| EdgeSnapshot {
                    from_package: edge.from_package.as_str().to_string(),
                    from_file: slash(&edge.from_file),
                    to_package: edge.to_package.as_str().to_string(),
                    to_file: edge.to_file.as_ref().map(|path| slash(path)),
                    line: edge.line,
                    raw_target: edge.raw_target.clone(),
                })
                .collect(),
            implementations: graph.implementations.clone(),
            injections: graph.injections.clone(),
            unresolved: graph.unresolved.clone(),
            diagnostics: graph.diagnostics.clone(),
        }
    }
}

pub(super) fn render_dot(graph: &ArchGraph) -> String {
    let mut out = String::from("digraph archmonitor {\n  rankdir=LR;\n");
    for package in graph.packages.values() {
        out.push_str(&format!(
            "  \"{}\" [label=\"{}\"];\n",
            escape_dot(package.id.as_str()),
            escape_dot(&package.name)
        ));
    }
    for edge in &graph.edges {
        out.push_str(&format!(
            "  \"{}\" -> \"{}\";\n",
            escape_dot(edge.from_package.as_str()),
            escape_dot(edge.to_package.as_str())
        ));
    }
    out.push_str("}\n");
    out
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn escape_dot(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
