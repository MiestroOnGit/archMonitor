mod active;
mod change;
mod code;
mod question;
mod snapshot;

use crate::config::{load_config, LoadedConfig, RawConfig};
use crate::coverage::unmatched_setting_notes;
use crate::discovery::{discover_with_configs_of, Excluded};
use crate::encapsulation::classify_visibility;
use crate::graph::{attach_file_metrics, attach_tokens, merge_graph, ArchGraph};
use crate::policy::PolicyIndex;
use crate::report::{CheckReport, Finding, OutputFormat};
use crate::rules::{builtin_rules, RuleEngine};
use crate::suppressions::{Comment, Suppressions};
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, SourceFile,
};
use code::Code;
use snapshot::{render_dot, GraphSnapshot};
use std::path::{Path, PathBuf};
use thiserror::Error;

pub use change::Base;
pub use question::{Answer, Question, Target};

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
    #[error(transparent)]
    Baseline(#[from] crate::baseline::BaselineError),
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
        Ok(self.run(&Code::current(options), options)?.report)
    }

    /// Check `code` with the config that `options` names.
    fn run(&self, code: &Code, options: &CheckOptions) -> Result<Checked, FacadeError> {
        let pipeline = self.run_pipeline_on(code, options)?;
        let mut graph = pipeline.graph;
        let policies = PolicyIndex::new(pipeline.config);
        self.classify_packages(&graph, &policies);
        let suppressions =
            Suppressions::read(&pipeline.files, &self.frontends, &mut graph.diagnostics);
        graph.accept_imports(|rule, file, line| suppressions.cover(rule, file, line));

        let mut notes = pipeline.notes;
        if policies.config().turns_on("no_duplicate_code") {
            let without = attach_tokens(&mut graph, &pipeline.files, &self.frontends);
            notes.extend(without.iter().map(|language| {
                format!("no_duplicate_code skips {language}, because its plugin reports no tokens")
            }));
        }
        let engine = RuleEngine::new(builtin_rules());
        let findings = engine.evaluate(&graph, &policies);

        let mut report = CheckReport {
            files_checked: graph.files.len(),
            files_excluded: pipeline.excluded.files.len(),
            directories_excluded: pipeline.excluded.directories.len(),
            excluded: pipeline.excluded,
            findings,
            diagnostics: std::mem::take(&mut graph.diagnostics),
            unresolved: std::mem::take(&mut graph.unresolved),
            notes,
            baseline_growth: policies.config().raw.baseline_growth(),
            ..CheckReport::default()
        };
        let accepted = suppressions.apply(&mut report, policies.config(), &graph);
        Ok(Checked {
            report,
            accepted,
            comments: suppressions.comments(),
            config: policies.config().clone(),
        })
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
        self.run_pipeline_on(&Code::current(options), options)
    }

    fn run_pipeline_on(
        &self,
        code: &Code,
        options: &CheckOptions,
    ) -> Result<Pipeline, FacadeError> {
        let config_path = resolved_config_path(options);
        let mut config = load_config(&options.project_root, config_path.as_deref())?;
        let frontend_refs: Vec<&dyn LanguageFrontend> = self
            .frontends
            .iter()
            .map(|frontend| frontend.as_ref())
            .collect();
        let source_root = code.root;
        config.raw.roots = code.roots(&config.raw.roots);
        let discovery = discover_with_configs_of(
            &options.project_root,
            source_root,
            &config,
            code.has_all_roots,
            &frontend_refs,
        )?;
        config.nested = discovery.nested;
        let mut notes = ignored_config_notes(&config);
        notes.extend(discovery.unreadable);
        notes.extend(coverage_notes(&config, &frontend_refs, &discovery.files));

        let roots = extract_roots(source_root, &config);
        let extract_cx = ExtractContext {
            project_root: source_root.to_path_buf(),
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
            excluded: discovery.excluded,
        })
    }

    fn classify_packages(&self, graph: &ArchGraph, policies: &PolicyIndex) {
        for package in graph.packages.values() {
            let policy = policies.for_package(package);
            let _visibility = classify_visibility(package, &policy.encapsulation);
        }
    }
}

/// The outcome of one check, with what a comparison of two needs.
struct Checked {
    report: CheckReport,
    /// Findings that a comment accepts.
    accepted: Vec<(Finding, Comment)>,
    comments: Vec<Comment>,
    config: LoadedConfig,
}

struct Pipeline {
    config: LoadedConfig,
    graph: ArchGraph,
    notes: Vec<String>,
    files: Vec<SourceFile>,
    excluded: Excluded,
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
            ("baseline", raw.baseline.is_some()),
            ("change_check", raw.change_check.is_some()),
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
