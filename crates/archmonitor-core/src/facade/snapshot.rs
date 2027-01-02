//! The graph as the `graph` command prints it.

use crate::graph::{ArchGraph, FileTokens, GraphFile, GraphFunction, Token};
use crate::policy::PolicyIndex;
use crate::rules::test_files;
use archmonitor_plugin_api::{LanguageId, TokenKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize)]
pub(super) struct GraphSnapshot {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    build_modules: Vec<archmonitor_plugin_api::BuildModule>,
    packages: Vec<PackageSnapshot>,
    types: Vec<TypeSnapshot>,
    edges: Vec<EdgeSnapshot>,
    implementations: Vec<archmonitor_plugin_api::ImplementationFact>,
    injections: Vec<archmonitor_plugin_api::InjectionFact>,
    unresolved: Vec<archmonitor_plugin_api::UnresolvedDependency>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    qualified: Vec<archmonitor_plugin_api::UnresolvedDependency>,
    diagnostics: Vec<archmonitor_plugin_api::ParseDiagnostic>,
    files: Vec<FileSnapshot>,
    functions: Vec<FunctionSnapshot>,
    /// By language. One that is missing reports no tests, which does not mean that the
    /// project has none.
    tests: BTreeMap<LanguageId, Vec<archmonitor_plugin_api::TestFact>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<Vec<TokensSnapshot>>,
}

#[derive(Serialize)]
struct FileSnapshot {
    path: String,
    language: String,
    line_count: u32,
    code_line_count: u32,
    /// Whether the rules take it for test code, by its path or because only a test
    /// build compiles it.
    in_test: bool,
}

#[derive(Serialize)]
struct FunctionSnapshot {
    name: String,
    scope: Option<String>,
    language: String,
    file: String,
    line: u32,
    line_count: u32,
    nesting_depth: u32,
    cyclomatic_complexity: u32,
}

/// The tokens of one file, each as `[text, line, kind, in_test]`. The text is a hash
/// and written as a string, because JSON readers round large numbers.
#[derive(Serialize)]
struct TokensSnapshot {
    file: String,
    language: String,
    tokens: Vec<(String, u32, &'static str, bool)>,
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
    nested_in_function: bool,
    is_static_nested: bool,
}

#[derive(Serialize)]
struct EdgeSnapshot {
    from_package: String,
    from_file: String,
    to_package: String,
    to_file: Option<String>,
    line: u32,
    raw_target: String,
    in_test: bool,
    type_only: bool,
}

impl GraphSnapshot {
    /// `with_tokens` says whether to list the tokens that the graph holds.
    pub(super) fn new(graph: &ArchGraph, policies: &PolicyIndex, with_tokens: bool) -> Self {
        let test_files = test_files(graph, policies);
        let mut unresolved = graph.unresolved.clone();
        let mut qualified = graph.qualified.clone();
        for import in unresolved.iter_mut().chain(&mut qualified) {
            import.in_test |= test_files.contains(import.from_file.as_path());
        }
        Self {
            build_modules: graph.modules.clone(),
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
                    nested_in_function: ty.nested_in_function,
                    is_static_nested: ty.is_static_nested,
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
                    in_test: edge.in_test || test_files.contains(edge.from_file.as_path()),
                    type_only: edge.type_only,
                })
                .collect(),
            implementations: graph.implementations.clone(),
            injections: graph.injections.clone(),
            unresolved,
            qualified,
            diagnostics: graph.diagnostics.clone(),
            files: graph
                .files
                .iter()
                .map(|file| FileSnapshot::of(file, test_files.contains(file.path.as_path())))
                .collect(),
            functions: graph.functions.iter().map(FunctionSnapshot::of).collect(),
            tests: graph.tests.clone(),
            tokens: with_tokens.then(|| graph.tokens.iter().map(TokensSnapshot::of).collect()),
        }
    }
}

impl FileSnapshot {
    fn of(file: &GraphFile, in_test: bool) -> Self {
        Self {
            path: slash(&file.path),
            language: file.language.as_str().to_string(),
            line_count: file.line_count,
            code_line_count: file.code_line_count,
            in_test,
        }
    }
}

impl FunctionSnapshot {
    fn of(function: &GraphFunction) -> Self {
        Self {
            name: function.name.clone(),
            scope: function.scope.clone(),
            language: function.language.as_str().to_string(),
            file: slash(&function.file),
            line: function.line,
            line_count: function.line_count,
            nesting_depth: function.nesting_depth,
            cyclomatic_complexity: function.cyclomatic_complexity,
        }
    }
}

impl TokensSnapshot {
    fn of(file: &FileTokens) -> Self {
        let token = |token: &Token| {
            let kind = match token.kind {
                TokenKind::Name => "name",
                TokenKind::Literal => "literal",
                TokenKind::Other => "other",
            };
            let text = format!("{:016x}", token.text);
            (text, token.line, kind, token.in_test)
        };
        Self {
            file: slash(&file.path),
            language: file.language.as_str().to_string(),
            tokens: file.tokens.iter().map(token).collect(),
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
