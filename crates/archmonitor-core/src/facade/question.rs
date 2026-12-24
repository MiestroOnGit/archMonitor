//! Ask whether a dependency may be added, before any code has it.

mod lookup;

use super::{CheckFacade, CheckOptions, FacadeError, Pipeline};
use crate::baseline::Baseline;
use crate::config::Growth;
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::{CheckReport, Finding};
use crate::rules::{builtin_rules, RuleEngine};
use crate::suppressions::Suppressions;
use archmonitor_plugin_api::UnresolvedDependency;
use lookup::{Lookup, Unit};

/// The line of the import that nobody has written yet. No file is that long.
const NEW_LINE: u32 = u32::MAX;

/// A dependency that somebody wants to add. A package goes by its name or path, and
/// a file by its path.
#[derive(Clone, Debug)]
pub struct Question {
    pub from: String,
    pub target: Target,
}

#[derive(Clone, Debug)]
pub enum Target {
    /// A package or a file of the project.
    Project(String),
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
        let policies = PolicyIndex::new(pipeline.config.clone());
        let lookup = Lookup::new(&pipeline.graph, &self.frontends);
        let (from, to, import) = match &question.target {
            Target::Library(library) => {
                let from = lookup.unit(&question.from)?;
                let import = Import::Library(library_import(&from, library));
                (from, library.clone(), import)
            }
            Target::Project(target) => {
                let (from, to) = lookup.pair(&question.from, target)?;
                let import = Import::Project(project_import(&from, &to, target));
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
        findings.iter_mut().for_each(hide_new_line);
        Ok(Answer {
            from: name,
            to,
            findings,
        })
    }

    fn evaluate(&self, pipeline: &mut Pipeline, policies: &PolicyIndex) -> Vec<Finding> {
        let graph = &mut pipeline.graph;
        let suppressions = Suppressions::read(&pipeline.files, &self.frontends, &mut Vec::new());
        graph
            .accept_cycle_imports(|file, line| suppressions.cover("no_package_cycles", file, line));
        let mut report = CheckReport {
            findings: RuleEngine::new(builtin_rules()).evaluate(graph, policies),
            ..CheckReport::default()
        };
        suppressions.apply(&mut report, policies.config(), graph);
        report.findings
    }
}

/// The import that the question is about.
enum Import {
    Library(UnresolvedDependency),
    Project(ResolvedEdge),
}

impl Import {
    /// Take out the imports that make the same dependency.
    fn take_out(&self, graph: &mut ArchGraph) {
        match self {
            Self::Library(import) => graph.unresolved.retain(|item| {
                (&item.from_package, &item.target) != (&import.from_package, &import.target)
            }),
            Self::Project(import) => {
                let mut edges = std::mem::take(&mut graph.edges);
                edges.retain(|edge| {
                    !graph.is_same_package(&edge.from_package, &import.from_package)
                        || !graph.is_same_package(&edge.to_package, &import.to_package)
                });
                graph.edges = edges;
            }
        }
    }

    fn add(self, graph: &mut ArchGraph) {
        match self {
            Self::Library(import) => graph.unresolved.push(import),
            Self::Project(import) => graph.edges.push(import),
        }
    }
}

fn library_import(from: &Unit, library: &str) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(from.package.id.clone()),
        from_file: from.importing_file(),
        line: NEW_LINE,
        target: library.to_string(),
        external: true,
        in_test: false,
    }
}

fn project_import(from: &Unit, to: &Unit, target: &str) -> ResolvedEdge {
    ResolvedEdge {
        from_package: from.package.id.clone(),
        from_file: from.importing_file(),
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
