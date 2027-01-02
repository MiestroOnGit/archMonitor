//! Project the declarations of one build without changing the source graph.
use super::{CheckFacade, Pipeline, UnitName};
use crate::config::LoadedConfig;
use crate::graph::configurations::{
    assignments::{Assignment, Options},
    Projection,
};
use crate::graph::{ArchGraph, GraphFile, GraphPackage, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::{Finding, RelatedLocation};
use crate::rules::RuleEngine;
use crate::suppressions::Suppressions;
use archmonitor_plugin_api::{
    slash_path, BuildModule, BuildReference, LanguageId, PackageId, SourceFile,
    UnresolvedDependency,
};
use std::path::Path;

impl CheckFacade {
    pub(super) fn read_projects(&self, pipeline: &mut Pipeline, manifests: Vec<SourceFile>) {
        if manifests.is_empty() {
            return;
        }
        let graph = &mut pipeline.graph;
        for frontend in &self.frontends {
            let modules = frontend.build_modules(&manifests, &pipeline.files, &mut pipeline.notes);
            for mut module in modules {
                filter_owners(&mut module, &pipeline.config, &mut pipeline.notes);
                note_uncertain_root(&module, &pipeline.config, &mut pipeline.notes);
                graph.modules.push(module);
            }
        }
        graph.manifests = manifests;
    }
}

/// A path to the importing manifest selects the build policies for `allows`.
pub(super) fn select_manifest(pipeline: &mut Pipeline, from: &UnitName, note: fn(&str)) {
    let path = Path::new(from.path.as_ref().unwrap_or(&from.name));
    if pipeline.graph.modules.iter().any(|m| m.manifest == path) {
        pipeline.config = pipeline.config.for_manifests();
        let mut notes = vec![];
        let projects = project_graph(&pipeline.graph, &pipeline.config, &mut notes);
        for item in notes {
            note(&item);
        }
        pipeline.files = std::mem::take(&mut pipeline.graph.manifests);
        pipeline.graph = projects;
    }
}

pub(super) fn check(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    engine: &RuleEngine,
    comments: &Suppressions,
    notes: &mut Vec<String>,
) -> Vec<Finding> {
    if graph.modules.is_empty() || policies.config().raw.build_rules.is_empty() {
        return vec![];
    }
    let config = policies.config().for_manifests();
    let mut projects = project_graph(graph, &config, notes);
    projects.accept_imports(|id, file, line| comments.cover(id, file, line));
    let rules = PolicyIndex::new(config);
    let mut findings = engine.evaluate(&projects, &rules);
    for item in &mut findings {
        item.message.insert_str(0, "build dependency: ");
        for dependency in &mut item.dependencies {
            dependency.insert_str(0, "build ");
        }
        let Some(file) = &item.file else { continue };
        if item.related.is_empty() {
            let found = projects
                .edges
                .iter()
                .find(|edge| &edge.from_file == file && item.line == Some(edge.line));
            if let Some(edge) = found {
                item.related.push(RelatedLocation {
                    file: file.clone(),
                    line: item.line,
                    message: edge.raw_target.clone(),
                });
            }
        }
    }
    findings
}

fn project_graph(source: &ArchGraph, config: &LoadedConfig, notes: &mut Vec<String>) -> ArchGraph {
    let mut projects = ArchGraph::default();
    let mut options = Options::default();
    for module in &source.modules {
        declare(&mut projects, module);
        for edge in &module.references {
            options.collect(&edge.condition);
        }
    }
    let mut uncertain = std::collections::BTreeSet::new();
    for (name, assignment) in options.builds(&config.raw.build_configurations, notes) {
        let mut graph = ArchGraph {
            packages: projects.packages.clone(),
            files: projects.files.clone(),
            ..Default::default()
        };
        let references = source
            .modules
            .iter()
            .flat_map(|m| m.references.iter().map(move |e| (m, e)));
        for (module, edge) in references {
            if let Err(reason) = add(&mut graph, module, edge, &assignment) {
                uncertain.insert(format!(
                    "uncertain build {name} at {}:{}: {reason}",
                    module.manifest.display(),
                    edge.line
                ));
            }
        }
        let names = (!name.is_empty()).then_some(name).into_iter().collect();
        projects.projections.push(Projection { names, graph });
    }
    notes.extend(uncertain);
    projects.union_imports();
    projects
}

fn id(path: &Path) -> PackageId {
    PackageId::new(&LanguageId::new("manifest"), &slash_path(path))
}

fn declare(graph: &mut ArchGraph, module: &BuildModule) {
    let path = module.manifest.clone();
    let language = LanguageId::new("manifest");
    graph.files.push(GraphFile {
        path: path.clone(),
        language: language.clone(),
        line_count: 0,
        code_line_count: 0,
    });
    graph.add_package(GraphPackage {
        id: id(&path),
        name: module.name.clone(),
        language,
        files: vec![path.clone()],
        path,
        parent: None,
        children: vec![],
    });
}

fn add(
    graph: &mut ArchGraph,
    module: &BuildModule,
    edge: &BuildReference,
    assignment: &Assignment,
) -> Result<(), String> {
    if !assignment.matches(&edge.condition)? {
        return Ok(());
    }
    let from_package = id(&module.manifest);
    let from_file = module.manifest.clone();
    let line = edge.line;
    let in_test = edge.kind == "dev";
    if let Some(target) = &edge.target {
        let to_package = id(target);
        if !graph.packages.contains_key(&to_package) {
            return Err(format!("no checked manifest for {}", target.display()));
        }
        graph.edges.push(ResolvedEdge {
            from_package,
            from_file,
            to_package,
            to_file: Some(target.clone()),
            line,
            raw_target: format!("{} {} from {}", edge.kind, edge.name, target.display()),
            type_only: false,
            in_test,
        });
    } else {
        graph.unresolved.push(UnresolvedDependency {
            from_package: Some(from_package),
            from_file,
            line,
            target: edge.name.clone(),
            external: true,
            in_test,
        });
    }
    Ok(())
}

/// Keep files that belong to the project in at least one checked configuration.
fn filter_owners(module: &mut BuildModule, config: &LoadedConfig, notes: &mut Vec<String>) {
    if module.owner_conditions.is_empty() {
        return;
    }
    let mut options = Options::default();
    for gate in module.owner_conditions.values() {
        options.collect(gate);
    }
    let builds = options.builds(&config.raw.build_configurations, notes);
    module.owners.retain(|path| {
        let Some(gate) = module.owner_conditions.get(path) else {
            return true;
        };
        let mut active = false;
        for (name, build) in &builds {
            match build.matches(gate) {
                Ok(value) => active |= value,
                Err(reason) => notes.push(format!(
                    "uncertain build {name} at {} for {}: {reason}",
                    module.manifest.display(),
                    path.display()
                )),
            }
        }
        active
    });
}

fn note_uncertain_root(module: &BuildModule, policy: &LoadedConfig, notes: &mut Vec<String>) {
    if module.root_namespace.is_none()
        && module
            .manifest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("csproj"))
        && policy.turns_on("namespace_matches_folders")
    {
        notes.push(format!(
            "{}: skipped namespace layout because RootNamespace depends on MSBuild",
            module.manifest.display()
        ));
    }
}
