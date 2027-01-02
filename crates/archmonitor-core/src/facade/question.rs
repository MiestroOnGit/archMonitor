//! Ask whether a dependency may be added, before any code has it.

mod lookup;
mod new_package;

use super::spelling::Spelling;
use super::{CheckFacade, CheckOptions, FacadeError, Pipeline};
use crate::baseline::Baseline;
use crate::config::Growth;
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::{CheckReport, Finding};
use crate::rules::{builtin_rules, is_test_file_of, RuleEngine};
use crate::suppressions::Suppressions;
use archmonitor_plugin_api::UnresolvedDependency;
use lookup::{Lookup, Unit};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// The line of the import that nobody has written yet. No file is that long.
const NEW_LINE: u32 = u32::MAX;

/// What somebody calls a package or a file. A package goes by its name or path, and a
/// file by its path.
#[derive(Clone, Debug, Default)]
pub struct UnitName {
    pub name: String,
    /// The path from the project root, if the name can also be one from elsewhere.
    pub path: Option<String>,
    /// Whether `path` is there. Then it counts before the name.
    pub exists: bool,
    /// Whether `name` can only be a path from the project root.
    pub is_path: bool,
}

impl UnitName {
    pub fn path(path: String) -> Self {
        Self {
            name: path,
            is_path: true,
            ..Self::default()
        }
    }
}

impl From<String> for UnitName {
    fn from(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }
}

/// A dependency that somebody wants to add.
#[derive(Clone, Debug)]
pub struct Question {
    pub from: UnitName,
    pub target: Target,
}

#[derive(Clone, Debug)]
pub enum Target {
    /// A package or a file of the project.
    Project(UnitName),
    Library(String),
}

#[derive(Clone, Debug)]
pub struct Answer {
    /// What the names in the question stand for.
    pub from: String,
    pub to: String,
    /// What the rules would report. Empty when they allow the dependency.
    pub findings: Vec<Finding>,
}

impl CheckFacade {
    /// Add the dependency to the graph, and see what the rules find in it then.
    pub fn allows(
        &self,
        options: &CheckOptions,
        question: &Question,
    ) -> Result<Answer, FacadeError> {
        let mut pipeline = self.run_pipeline(options)?;
        super::projects::select_manifest(&mut pipeline, &question.from, self.note);
        let policies = PolicyIndex::new(pipeline.config.clone());
        let spelling = Spelling::new(options, &pipeline);
        let lookup = Lookup::new(&pipeline.graph, &self.frontends, spelling);
        let (from, to, import) = match &question.target {
            Target::Library(library) => {
                let from = lookup.unit(&question.from)?;
                let import = |file| library_import(&from, file, library);
                let files = importing_files(&from, &policies);
                let import = Import::Library(files.into_iter().map(import).collect());
                (from, library.clone(), import)
            }
            Target::Project(target) => {
                let (from, to) = lookup.pair(&question.from, target)?;
                let import = |file| project_import(&from, file, &to, &target.name);
                let files = importing_files(&from, &policies);
                let import = Import::Project(files.into_iter().map(import).collect());
                let name = to.name();
                pipeline.graph.add_package(to.package);
                (from, name, import)
            }
        };
        let name = from.name();
        pipeline.graph.add_package(from.package);

        // Where the code has this dependency already, its findings count as well.
        import.take_out(&mut pipeline.graph);
        let before = self.evaluate(&mut pipeline, &policies);
        import.add(&mut pipeline.graph);
        let mut findings = self.evaluate(&mut pipeline, &policies);
        let growth = Growth::Percent(0);
        Baseline::from_findings(&before).drop_known(&mut findings, &Baseline::default(), growth);
        findings.extend(self.new_ways(&mut pipeline, &policies));
        findings.iter_mut().for_each(hide_new_line);
        // Each file of a package got the import, and one of them shows the problem.
        let mut seen = BTreeSet::new();
        findings.retain(|finding| seen.insert((finding.rule_id.clone(), finding.message.clone())));
        Ok(Answer {
            from: name,
            to,
            findings,
        })
    }

    /// The forbidden paths that start with the new import. Without this, one that the
    /// package has already hides them, because each pair of packages gets one finding.
    fn new_ways(&self, pipeline: &mut Pipeline, policies: &PolicyIndex) -> Vec<Finding> {
        let new = pipeline.graph.edges.iter().rfind(|it| it.line == NEW_LINE);
        let Some(from) = new.map(|import| import.from_package.clone()) else {
            return Vec::new();
        };
        for projection in &mut pipeline.graph.projections {
            only_new_edges(&mut projection.graph, &from);
        }
        only_new_edges(&mut pipeline.graph, &from);
        let mut findings = self.evaluate(pipeline, policies);
        findings.retain(|it| it.line == Some(NEW_LINE) && it.rule_id == "forbidden_dependencies");
        findings
    }

    fn evaluate(&self, pipeline: &mut Pipeline, policies: &PolicyIndex) -> Vec<Finding> {
        let graph = &mut pipeline.graph;
        let suppressions = Suppressions::read(&pipeline.files, &self.frontends, &mut Vec::new());
        graph.accept_imports(|rule, file, line| suppressions.cover(rule, file, line));
        let mut report = CheckReport {
            findings: RuleEngine::new(builtin_rules()).evaluate(graph, policies),
            ..CheckReport::default()
        };
        suppressions.apply(&mut report, policies.config(), graph);
        report.findings
    }
}

fn only_new_edges(graph: &mut ArchGraph, from: &archmonitor_plugin_api::PackageId) {
    let mut edges = std::mem::take(&mut graph.edges);
    edges.retain(|edge| edge.line == NEW_LINE || !graph.is_same_package(&edge.from_package, from));
    graph.edges = edges;
}

/// The import that the question is about, once for each file that could have it.
enum Import {
    Library(Vec<UnresolvedDependency>),
    Project(Vec<ResolvedEdge>),
}

impl Import {
    /// Take out the imports that make the same dependency.
    fn take_out(&self, graph: &mut ArchGraph) {
        for projection in &mut graph.projections {
            self.take_out(&mut projection.graph);
        }
        match self {
            Self::Library(imports) => {
                let Some(import) = imports.first() else {
                    return;
                };
                let different = |item: &UnresolvedDependency| {
                    (&item.from_package, &item.target) != (&import.from_package, &import.target)
                };
                graph.unresolved.retain(different);
                graph.qualified.retain(different);
            }
            Self::Project(imports) => {
                let Some(import) = imports.first() else {
                    return;
                };
                let mut edges = std::mem::take(&mut graph.edges);
                edges.retain(|edge| {
                    !graph.is_same_package(&edge.from_package, &import.from_package)
                        || !graph.is_same_package(&edge.to_package, &import.to_package)
                });
                graph.edges = edges;
            }
        }
    }

    fn add_active(&self, graph: &mut ArchGraph, all: &[crate::GraphFile]) {
        let active = |path: &PathBuf| {
            graph.files.iter().any(|f| f.path == *path) || !all.iter().any(|f| f.path == *path)
        };
        match self {
            Self::Library(imports) => graph
                .unresolved
                .extend(imports.iter().filter(|i| active(&i.from_file)).cloned()),
            Self::Project(imports) => graph.edges.extend(
                imports
                    .iter()
                    .filter(|i| active(&i.from_file) && i.to_file.as_ref().is_none_or(active))
                    .cloned(),
            ),
        }
    }

    fn add(self, graph: &mut ArchGraph) {
        for projection in &mut graph.projections {
            self.add_active(&mut projection.graph, &graph.files);
        }
        match self {
            Self::Library(imports) => graph.unresolved.extend(imports),
            Self::Project(imports) => graph.edges.extend(imports),
        }
    }
}

/// The files that get the import. For a package, those are all with production code,
/// because a rule can exclude one of them, and many rules skip tests.
fn importing_files(from: &Unit, policies: &PolicyIndex) -> Vec<PathBuf> {
    if let Some(file) = &from.file {
        return vec![file.clone()];
    }
    let package = &from.package;
    let policy = policies.for_package(package);
    let files = package.files.iter();
    let production: Vec<PathBuf> = files
        .filter(|file| !is_test_file_of(&policy, file))
        .cloned()
        .collect();
    if !production.is_empty() {
        production
    } else if !package.files.is_empty() {
        package.files.clone()
    } else {
        vec![package.path.join("new")]
    }
}

fn library_import(from: &Unit, file: PathBuf, library: &str) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(from.package.id.clone()),
        from_file: file,
        line: NEW_LINE,
        target: library.to_string(),
        external: true,
        in_test: false,
    }
}

fn project_import(from: &Unit, file: PathBuf, to: &Unit, target: &str) -> ResolvedEdge {
    ResolvedEdge {
        from_package: from.package.id.clone(),
        from_file: file,
        to_package: to.package.id.clone(),
        to_file: to.file.clone(),
        line: NEW_LINE,
        raw_target: target.to_string(),
        in_test: false,
        type_only: false,
    }
}

fn hide_new_line(finding: &mut Finding) {
    let lines = finding.related.iter_mut().map(|item| &mut item.line);
    for line in lines.chain([&mut finding.line]) {
        line.take_if(|line| *line == NEW_LINE);
    }
}
