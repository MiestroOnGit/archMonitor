pub(crate) mod configurations;
mod function_names;
mod supertypes;
pub(crate) use supertypes::resolve_peers;
mod tokens;
mod type_uses;
use type_uses::graph_type;
pub use type_uses::GraphType;
mod usage;

pub use self::function_names::FunctionNames;
use self::supertypes::link_supertypes;
pub(crate) use self::tokens::{attach_tokens, FileTokens, Token};
pub(crate) use self::usage::{find_unused, UnusedFunction};
use crate::history::History;
use archmonitor_plugin_api::{
    EdgeFact, FileMetrics, FunctionFact, ImplementationFact, InjectionFact, LanguageFacts,
    LanguageFrontend, LanguageId, PackageFact, PackageId, ParseDiagnostic, SourceFile, TestFact,
    TypeId, UnresolvedDependency,
};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct ArchGraph {
    pub(crate) go: Vec<archmonitor_plugin_api::GoFact>,
    pub packages: BTreeMap<PackageId, GraphPackage>,
    pub types: BTreeMap<TypeId, GraphType>,
    pub edges: Vec<ResolvedEdge>,
    pub(crate) type_uses: Vec<type_uses::TypeEdge>,
    pub(crate) ambiguous_type_uses: BTreeSet<(PathBuf, u32)>,
    pub(crate) uncertain_items: Vec<(PackageId, PathBuf, u32, String)>,
    pub(crate) crate_items: Vec<archmonitor_plugin_api::ItemUse>,
    pub(crate) projections: Vec<configurations::Projection>,
    pub(crate) modules: Vec<archmonitor_plugin_api::BuildModule>,
    pub(crate) manifests: Vec<SourceFile>,
    pub(crate) build_notes: Vec<String>,
    pub(crate) npm_packages: BTreeMap<PathBuf, archmonitor_plugin_api::NpmManifest>,
    pub(crate) type_only_external: Vec<(PathBuf, u32, String)>,
    pub(crate) import_access: Vec<archmonitor_plugin_api::ImportAccess>,
    pub(crate) private_python_imports: Vec<archmonitor_plugin_api::PrivatePythonImport>,
    pub implementations: Vec<ImplementationFact>,
    pub injections: Vec<InjectionFact>,
    pub(crate) qualified: Vec<UnresolvedDependency>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub files: Vec<GraphFile>,
    pub functions: Vec<GraphFunction>,
    /// The functions of test code, by the language that reports them.
    pub(crate) tests: BTreeMap<LanguageId, Vec<TestFact>>,
    /// The path that code imports a package by, if its language has rules about it.
    pub(crate) import_paths: BTreeMap<PackageId, String>,
    /// Files that only a test build compiles, because another file says so,
    /// each with the language that knows it.
    pub(crate) test_files: BTreeSet<(LanguageId, PathBuf)>,
    /// The tokens of each file, if a rule needs them.
    pub(crate) tokens: Vec<FileTokens>,
    /// The functions without a use, if a rule needs them.
    pub(crate) unused_functions: Vec<UnusedFunction>,
    /// The languages whose files use the others of their package without an import.
    pub(crate) whole_package_languages: BTreeSet<LanguageId>,
    /// Imports that a comment accepts as part of a cycle, as file and line.
    pub(crate) accepted_file_cycles: BTreeSet<(PathBuf, u32)>,
    pub(crate) accepted_cycle_imports: BTreeSet<(PathBuf, u32)>,
    /// Imports that a comment accepts as a part of a forbidden path.
    pub(crate) accepted_indirect: BTreeMap<&'static str, BTreeSet<(PathBuf, u32)>>,
    pub(crate) accepted_paths: BTreeSet<(PathBuf, u32)>,
    /// The version from before a change, for the rules about what a change does.
    pub(crate) earlier: Option<Earlier>,
}

/// The code from before a change.
#[derive(Clone, Debug)]
pub(crate) struct Earlier {
    pub(crate) graph: Rc<ArchGraph>,
    /// Files that the change renamed, from the old path to the new one.
    pub(crate) renames: HashMap<PathBuf, PathBuf>,
    pub(crate) history: Rc<dyn History>,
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
pub struct GraphFile {
    pub path: PathBuf,
    pub language: LanguageId,
    pub line_count: u32,
    pub code_line_count: u32,
}

#[derive(Clone, Debug)]
pub struct GraphFunction {
    pub name: String,
    /// See [`FunctionFact::scope`].
    pub scope: Option<String>,
    pub language: LanguageId,
    pub file: PathBuf,
    pub line: u32,
    pub line_count: u32,
    pub nesting_depth: u32,
    pub cyclomatic_complexity: u32,
    pub declaration: Option<(std::ops::Range<usize>, String)>,
}

#[derive(Clone, Debug)]
pub struct ResolvedEdge {
    pub from_package: PackageId,
    pub from_file: PathBuf,
    pub to_package: PackageId,
    pub to_file: Option<PathBuf>,
    pub line: u32,
    pub raw_target: String,
    /// See [`EdgeFact::in_test`]. The rules also look at the path of the file.
    pub in_test: bool,
    /// See [`EdgeFact::type_only`].
    pub type_only: bool,
}

impl ResolvedEdge {
    /// Whether this is a Rust `mod name;` in `from`. It places a file in the module
    /// tree and uses nothing from it. A real use has an edge of its own.
    pub(crate) fn is_rust_mod_declaration(&self, from: &GraphPackage) -> bool {
        from.language == LanguageId::rust() && self.raw_target.starts_with("mod ")
    }
}

/// Languages that share their packages. A directory with `a.ts` and `b.js` is one
/// package to its readers, and so is a Java package that also holds Kotlin,
/// although each frontend reports its own.
const SHARED_PACKAGES: &[&[&str]] = &[
    &["javascript", "typescript"],
    &["c", "cpp"],
    &["java", "kotlin"],
];

impl ArchGraph {
    pub(crate) fn libraries(&self) -> impl Iterator<Item = &UnresolvedDependency> {
        self.unresolved.iter().chain(&self.qualified)
    }

    /// Remember the imports that comments accept, where `accepts` gets a rule with a
    /// file and a line.
    pub(crate) fn accept_imports(&mut self, accepts: impl Fn(&str, &Path, u32) -> bool) {
        let accepted = |rule: &str| {
            let edges = self.edges.iter().map(|edge| (&edge.from_file, edge.line));
            let libraries = self.unresolved.iter().chain(&self.qualified);
            let libraries = libraries.map(|item| (&item.from_file, item.line));
            edges
                .chain(libraries)
                .filter(|(file, line)| accepts(rule, file, *line))
                .map(|(file, line)| (file.clone(), line))
                .collect()
        };
        for edge in &mut self.type_uses {
            edge.accepted = accepts("no_type_cycles", &edge.file, edge.line);
        }
        self.accepted_file_cycles = accepted("no_file_cycles");
        self.accepted_indirect.insert(
            "package_dependency_direction",
            accepted("package_dependency_direction"),
        );
        self.accepted_indirect
            .insert("independent_packages", accepted("independent_packages"));
        self.accepted_indirect.insert(
            "no_private_header_leaks",
            accepted("no_private_header_leaks"),
        );
        self.accepted_paths = accepted("forbidden_dependencies");
        self.accepted_cycle_imports = accepted("no_package_cycles");
    }

    /// Add a package, unless the graph has it.
    pub(crate) fn add_package(&mut self, package: GraphPackage) {
        self.packages.entry(package.id.clone()).or_insert(package);
    }

    /// The packages that `id` stands for, in a fixed order: itself, and the package
    /// of the same name as reported by a related language.
    pub(crate) fn shared_packages(&self, id: &PackageId) -> Vec<&GraphPackage> {
        let parts = id.as_str().split_once(':');
        let shared = parts.and_then(|(language, name)| {
            let family = SHARED_PACKAGES.iter().find(|all| all.contains(&language))?;
            Some((family, name))
        });
        match shared {
            Some((family, name)) => family
                .iter()
                .filter_map(|language| {
                    let id = PackageId::new(&LanguageId::new(*language), name);
                    self.packages.get(&id)
                })
                .collect(),
            None => self.packages.get(id).into_iter().collect(),
        }
    }

    /// The one id that stands for all of `shared_packages`.
    pub(crate) fn shared_id(&self, id: &PackageId) -> PackageId {
        let first = self.shared_packages(id).first().map(|item| item.id.clone());
        first.unwrap_or_else(|| id.clone())
    }

    pub(crate) fn is_same_package(&self, left: &PackageId, right: &PackageId) -> bool {
        left == right || self.shared_id(left) == self.shared_id(right)
    }
}

/// Merge resolved frontend facts into one language-neutral graph.
pub fn merge_graph(facts: &[LanguageFacts]) -> ArchGraph {
    merge_with_links(facts, None)
}

pub(crate) fn merge_with_links(
    facts: &[LanguageFacts],
    links: Option<&dyn archmonitor_plugin_api::SourceLinks>,
) -> ArchGraph {
    let mut graph = ArchGraph::default();
    for item in facts {
        absorb_language_facts(&mut graph, item);
    }
    link_supertypes(&mut graph, facts);
    type_uses::resolve(&mut graph, facts, links);
    fill_package_children(&mut graph);
    sort_package_members(&mut graph);
    graph
}

fn absorb_language_facts(graph: &mut ArchGraph, item: &LanguageFacts) {
    graph
        .uncertain_items
        .extend(item.sites.uncertain_items.clone());
    graph.crate_items.extend(item.sites.crate_items.clone());
    graph.diagnostics.extend(item.diagnostics.clone());
    graph.qualified.extend(item.qualified.clone());
    graph.unresolved.extend(item.unresolved.clone());
    graph.import_access.extend(item.import_access.clone());
    graph
        .private_python_imports
        .extend(item.private_python_imports.clone());
    graph.npm_packages.extend(item.npm_packages.clone());
    graph
        .type_only_external
        .extend(item.type_only_external.clone());
    graph.implementations.extend(item.implementations.clone());
    graph.injections.extend(item.injections.clone());
    graph.go.extend(item.go.clone());
    graph.import_paths.extend(item.import_paths.clone());
    let test_files = item.test_files.iter().cloned();
    graph
        .test_files
        .extend(test_files.map(|file| (item.language.clone(), file)));
    if item.whole_packages {
        graph.whole_package_languages.insert(item.language.clone());
    }
    graph.functions.extend(
        item.functions
            .iter()
            .map(|function| graph_function(item, function)),
    );
    if let Some(tests) = &item.tests {
        graph.tests.insert(item.language.clone(), tests.clone());
    }
    for package in &item.packages {
        merge_package(graph, package);
    }
    for ty in &item.types {
        graph.types.insert(ty.id.clone(), graph_type(item, ty));
    }
    for edge in &item.edges {
        graph.edges.push(graph_edge(edge));
    }
}

fn merge_package(graph: &mut ArchGraph, package: &PackageFact) {
    match graph.packages.get_mut(&package.id) {
        Some(existing) => fill_existing_package(existing, package),
        None => {
            graph
                .packages
                .insert(package.id.clone(), new_graph_package(package));
        }
    }
}

fn fill_existing_package(existing: &mut GraphPackage, package: &PackageFact) {
    if existing.name.is_empty() {
        existing.name = package.name.clone();
    }
    if existing.path.as_os_str().is_empty() {
        existing.path = package.path.clone();
    }
    if existing.parent.is_none() {
        existing.parent = package.parent.clone();
    }
    union_package_files(existing, &package.files);
}

fn union_package_files(existing: &mut GraphPackage, files: &[PathBuf]) {
    for file in files {
        if !existing.files.contains(file) {
            existing.files.push(file.clone());
        }
    }
}

fn new_graph_package(package: &PackageFact) -> GraphPackage {
    GraphPackage {
        id: package.id.clone(),
        name: package.name.clone(),
        language: package.language.clone(),
        path: package.path.clone(),
        parent: package.parent.clone(),
        children: Vec::new(),
        files: package.files.clone(),
    }
}

fn graph_edge(edge: &EdgeFact) -> ResolvedEdge {
    ResolvedEdge {
        from_package: edge.from_package.clone(),
        from_file: edge.from_file.clone(),
        to_package: edge.to_package.clone(),
        to_file: edge.to_file.clone(),
        line: edge.line,
        raw_target: edge.raw_target.clone(),
        in_test: edge.in_test,
        type_only: edge.type_only,
    }
}

fn fill_package_children(graph: &mut ArchGraph) {
    let parents: Vec<(PackageId, PackageId)> = graph
        .packages
        .values()
        .filter_map(|pkg| pkg.parent.clone().map(|parent| (parent, pkg.id.clone())))
        .collect();
    for (parent, child) in parents {
        add_child_package(graph, parent, child);
    }
}

fn add_child_package(graph: &mut ArchGraph, parent: PackageId, child: PackageId) {
    let Some(pkg) = graph.packages.get_mut(&parent) else {
        return;
    };
    if !pkg.children.contains(&child) {
        pkg.children.push(child);
    }
}

fn sort_package_members(graph: &mut ArchGraph) {
    for pkg in graph.packages.values_mut() {
        pkg.children.sort();
        pkg.files.sort();
    }
}

/// Record discovered source files and their line counts on the graph.
pub fn attach_file_metrics(
    graph: &mut ArchGraph,
    files: &[SourceFile],
    frontends: &[&dyn LanguageFrontend],
) {
    graph.files = files
        .par_iter()
        .map(|file| graph_file(file, frontends))
        .collect();
}

fn graph_file(file: &SourceFile, frontends: &[&dyn LanguageFrontend]) -> GraphFile {
    let metrics = frontends
        .iter()
        .find(|frontend| frontend.id() == file.language)
        .map(|frontend| frontend.file_metrics(file))
        .unwrap_or_else(|| FileMetrics::physical(&file.contents));
    GraphFile {
        path: file.relative_path.clone(),
        language: file.language.clone(),
        line_count: metrics.line_count,
        code_line_count: metrics.code_line_count,
    }
}

fn graph_function(item: &LanguageFacts, function: &FunctionFact) -> GraphFunction {
    GraphFunction {
        name: function.name.clone(),
        scope: function.scope.clone(),
        language: item.language.clone(),
        file: function.file.clone(),
        line: function.line,
        line_count: function.line_count,
        nesting_depth: function.nesting_depth,
        cyclomatic_complexity: function.cyclomatic_complexity,
        declaration: function.declaration.clone(),
    }
}
