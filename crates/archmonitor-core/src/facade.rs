use crate::config::{load_config, LoadedConfig, RawConfig};
use crate::coverage::unmatched_setting_notes;
use crate::discovery::discover_files;
use crate::encapsulation::classify_visibility;
use crate::graph::{attach_file_metrics, merge_graph, ArchGraph};
use crate::policy::PolicyIndex;
use crate::report::{CheckReport, OutputFormat};
use crate::rules::{builtin_rules, RuleEngine};
use crate::suppressions::Suppressions;
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, SourceFile,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FacadeError {
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    #[error("frontend {language}: {source}")]
    Frontend {
        language: String,
        #[source]
        source: FrontendError,
    },
    #[error("{0}")]
    Message(String),
}

#[derive(Clone, Debug)]
pub struct CheckOptions {
    pub project_root: PathBuf,
    pub config_path: Option<PathBuf>,
    pub format: OutputFormat,
}

/// Only entry used by CLI, tests, and adapters.
pub struct CheckFacade {
    frontends: Vec<Box<dyn LanguageFrontend>>,
}

impl CheckFacade {
    pub fn new(frontends: Vec<Box<dyn LanguageFrontend>>) -> Self {
        Self { frontends }
    }

    pub fn frontends(&self) -> &[Box<dyn LanguageFrontend>] {
        &self.frontends
    }

    pub fn check(&self, options: &CheckOptions) -> Result<CheckReport, FacadeError> {
        let pipeline = self.run_pipeline(options)?;
        let mut graph = pipeline.graph;
        let policies = PolicyIndex::new(pipeline.config);
        self.classify_packages(&graph, &policies);
        let suppressions =
            Suppressions::read(&pipeline.files, &self.frontends, &mut graph.diagnostics);
        graph
            .accept_cycle_imports(|file, line| suppressions.cover("no_package_cycles", file, line));

        let engine = RuleEngine::new(builtin_rules());
        let findings = engine.evaluate(&graph, &policies);

        let mut report = CheckReport {
            files_checked: graph.files.len(),
            findings,
            diagnostics: std::mem::take(&mut graph.diagnostics),
            unresolved: std::mem::take(&mut graph.unresolved),
            notes: pipeline.notes,
            ..CheckReport::default()
        };
        suppressions.apply(&mut report, policies.config(), &graph);
        Ok(report)
    }

    pub fn graph_json(&self, options: &CheckOptions) -> Result<String, FacadeError> {
        let pipeline = self.run_pipeline(options)?;
        let snapshot = GraphSnapshot::from_graph(&pipeline.graph);
        serde_json::to_string_pretty(&snapshot)
            .map_err(|err| FacadeError::Message(format!("failed to serialize graph: {err}")))
    }

    pub fn graph_dot(&self, options: &CheckOptions) -> Result<String, FacadeError> {
        let pipeline = self.run_pipeline(options)?;
        Ok(render_dot(&pipeline.graph))
    }

    fn run_pipeline(&self, options: &CheckOptions) -> Result<Pipeline, FacadeError> {
        let config_path = resolved_config_path(options);
        let mut config = load_config(&options.project_root, config_path.as_deref())?;
        let frontend_refs: Vec<&dyn LanguageFrontend> = self
            .frontends
            .iter()
            .map(|frontend| frontend.as_ref())
            .collect();
        let discovery = discover_files(&options.project_root, &config, &frontend_refs)?;
        config.nested = discovery.nested;
        let mut notes = ignored_config_notes(&config);
        notes.extend(discovery.unreadable);
        notes.extend(coverage_notes(&config, &frontend_refs, &discovery.files));

        let roots = extract_roots(&options.project_root, &config);
        let extract_cx = ExtractContext {
            project_root: options.project_root.clone(),
            roots,
            files: discovery.files.clone(),
        };

        let mut facts = Vec::new();
        for frontend in &self.frontends {
            let files: Vec<SourceFile> = discovery
                .files
                .iter()
                .filter(|file| file.language == frontend.id())
                .cloned()
                .collect();
            if files.is_empty() {
                continue;
            }
            let extracted =
                frontend
                    .extract(&extract_cx, &files)
                    .map_err(|source| FacadeError::Frontend {
                        language: frontend.id().to_string(),
                        source,
                    })?;
            facts.push(normalize_facts(frontend.as_ref(), extracted));
        }

        let mut graph = merge_graph(&facts);
        attach_file_metrics(&mut graph, &discovery.files, &frontend_refs);
        if !discovery.files.is_empty() {
            notes.extend(unmatched_setting_notes(&config, &graph));
        }
        Ok(Pipeline {
            config,
            graph,
            notes,
            files: discovery.files,
        })
    }

    fn classify_packages(&self, graph: &ArchGraph, policies: &PolicyIndex) {
        for package in graph.packages.values() {
            let policy = policies.for_package(package);
            let _visibility = classify_visibility(package, &policy.encapsulation);
        }
    }
}

struct Pipeline {
    config: LoadedConfig,
    graph: ArchGraph,
    notes: Vec<String>,
    files: Vec<SourceFile>,
}

/// Name the configs and settings that a nested or a YAML config leaves without effect.
fn ignored_config_notes(config: &LoadedConfig) -> Vec<String> {
    let nested = config.nested.iter().map(|nested| &nested.config);
    let mut notes: Vec<String> = [config]
        .into_iter()
        .chain(nested)
        .filter_map(|config| config.ignored_toml.as_ref())
        .map(|ignored| {
            format!(
                "ignored TOML config {} because YAML is present",
                ignored.display()
            )
        })
        .collect();
    for nested in &config.nested {
        let raw = &nested.config.raw;
        let settings = [
            (
                "roots",
                raw.roots.iter().any(|root| !is_whole_directory(root)),
            ),
            ("respect_gitignore", !raw.respect_gitignore),
        ];
        for (setting, _) in settings.iter().filter(|(_, is_set)| *is_set) {
            notes.push(format!(
                "{}: '{setting}' applies to the whole project, so only the config of the project root can set it",
                nested.relative_path()
            ));
        }
    }
    notes
}

fn is_whole_directory(root: &str) -> bool {
    matches!(root, "." | "./")
}

/// Point out configs that load but leave nothing for the rules to look at.
fn coverage_notes(
    config: &LoadedConfig,
    frontends: &[&dyn LanguageFrontend],
    files: &[SourceFile],
) -> Vec<String> {
    let mut notes = Vec::new();
    if files.is_empty() {
        notes.push("no source files matched the configured roots; nothing was checked".into());
    }
    notes.extend(unknown_language_notes(&config.raw, frontends));
    for nested in &config.nested {
        let found = unknown_language_notes(&nested.config.raw, frontends);
        notes.extend(found.map(|note| format!("{}: {note}", nested.relative_path())));
    }
    notes
}

fn unknown_language_notes<'a>(
    raw: &'a RawConfig,
    frontends: &'a [&dyn LanguageFrontend],
) -> impl Iterator<Item = String> + 'a {
    let languages = raw.overrides.iter().flat_map(|item| &item.languages);
    languages
        .filter(|language| {
            !frontends.iter().any(|item| item.id().as_str() == language.as_str())
        })
        .map(|language| {
            format!(
                "override names language '{language}', which no built-in frontend or plugin provides"
            )
        })
}

fn resolved_config_path(options: &CheckOptions) -> Option<PathBuf> {
    options.config_path.as_ref().map(|path| {
        if path.is_absolute() {
            path.clone()
        } else {
            options.project_root.join(path)
        }
    })
}

fn extract_roots(project_root: &Path, config: &LoadedConfig) -> Vec<PathBuf> {
    if config.raw.roots.is_empty() {
        vec![project_root.to_path_buf()]
    } else {
        config
            .raw
            .roots
            .iter()
            .map(|root| {
                let path = PathBuf::from(root);
                if path.is_absolute() {
                    path
                } else {
                    project_root.join(path)
                }
            })
            .collect()
    }
}

fn normalize_facts(frontend: &dyn LanguageFrontend, mut facts: LanguageFacts) -> LanguageFacts {
    if facts.language.as_str().is_empty() {
        facts.language = frontend.id();
    }
    facts
}

#[derive(Serialize)]
struct GraphSnapshot {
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
    fn from_graph(graph: &ArchGraph) -> Self {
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

fn render_dot(graph: &ArchGraph) -> String {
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
