//! Print the rules that apply to a project or to one path in it.

use super::spelling::Spelling;
use super::{CheckFacade, CheckOptions, FacadeError};
use crate::config::Severity;
use crate::discovery::covers;
use crate::graph::ArchGraph;
use crate::policy::{PolicyIndex, ResolvedPolicy, ResolvedRule};
use crate::report::severity_label;
use crate::rules::{path_excluded, rule_summary};
use crate::scope::Scoped;
use archmonitor_plugin_api::{slash_path, LanguageId};
use std::collections::BTreeSet;
use std::path::Path;

impl CheckFacade {
    /// The rules that are on, with their settings. Without a path, those of the
    /// root config.
    pub fn active_rules(
        &self,
        options: &CheckOptions,
        path: Option<&Path>,
    ) -> Result<String, FacadeError> {
        let pipeline = self.run_pipeline_on(
            &super::code::Code::current(options),
            options,
            super::Purpose::Settings,
        )?;
        let path = path.map(|path| Spelling::new(options, &pipeline).in_graph(&slash_path(path)));
        let path = path.as_deref().map(Path::new);
        let policies = PolicyIndex::new(pipeline.config);
        let Some(path) = path else {
            return Ok(root_rules(&policies));
        };
        if pipeline
            .graph
            .modules
            .iter()
            .any(|module| module.manifest == path)
        {
            return Ok(manifest_rules(policies.config()));
        }
        let languages = self.languages_at(path, &pipeline.graph);
        if languages.is_empty() {
            let path = slash_path(path);
            return Err(FacadeError::Message(format!("no source file is in {path}")));
        }
        let files = &pipeline.graph.files;
        let has_file = is_root(path) || files.iter().any(|file| file.path.starts_with(path));
        // A file that is there already would be in the graph.
        let is_new = !options.project_root.join(path).exists();
        if !has_file && !(is_new && covers(&options.project_root, policies.config(), path)?) {
            return Err(FacadeError::Message(format!(
                "no check reads {}; it is outside `roots`, or an exclude or .gitignore names it",
                slash_path(path)
            )));
        }
        let mut described: Vec<(String, Vec<&str>)> = Vec::new();
        for language in &languages {
            let policy = policies.for_language_path(language, path);
            let text = describe(&policy, Some(path));
            match described.iter_mut().find(|(other, _)| *other == text) {
                Some((_, languages)) => languages.push(language.as_str()),
                None => described.push((text, vec![language.as_str()])),
            }
        }
        let sections = described.iter().map(|(text, languages)| {
            format!("{} ({})\n{text}", slash_path(path), languages.join(", "))
        });
        Ok(sections.collect::<Vec<_>>().join("\n"))
    }

    /// The languages of the files at `path`. A file may be a new one.
    fn languages_at(&self, path: &Path, graph: &ArchGraph) -> BTreeSet<LanguageId> {
        let files = graph.files.iter();
        let found: BTreeSet<LanguageId> = files
            .filter(|file| is_root(path) || file.path.starts_with(path))
            .map(|file| file.language.clone())
            .collect();
        if !found.is_empty() {
            return found;
        }
        let extension = path.extension().and_then(|extension| extension.to_str());
        let frontends = self.frontends.iter();
        frontends
            .filter(|item| extension.is_some_and(|it| item.file_extensions().contains(&it)))
            .map(|item| item.id())
            .collect()
    }
}

fn is_root(path: &Path) -> bool {
    path == Path::new(".")
}

fn describe(policy: &ResolvedPolicy, path: Option<&Path>) -> String {
    let is_active = |rule: &&ResolvedRule| {
        let is_excluded = path.is_some_and(|path| path_excluded(path, &rule.params.exclude));
        rule.enabled && rule.severity != Severity::Off && !is_excluded
    };
    let mut out = String::new();
    for rule in policy.rules.values().filter(is_active) {
        let limit = rule.params.max.or(rule.params.min);
        let limit = limit.map(|limit| format!(": {limit}")).unwrap_or_default();
        out.push_str(&format!(
            "{} {}{limit}\n  {}\n",
            severity_label(rule.severity),
            rule.id,
            rule_summary(&rule.id)
        ));
        for setting in settings(rule, policy) {
            out.push_str(&format!("  {setting}\n"));
        }
    }
    if out.is_empty() {
        out.push_str("No rule applies.\n");
    }
    out
}

/// The settings that say more than the limit.
fn settings(rule: &ResolvedRule, policy: &ResolvedPolicy) -> Vec<String> {
    let params = &rule.params;
    let mut lines = boundary_settings(rule, policy);
    if !params.layers.value.is_empty() {
        let layers = params.layers.value.join(", ");
        let from = relative_note(&params.layers);
        lines.push(format!(
            "layers, each of which may use itself and those after it: {layers}{from}"
        ));
    }
    let from = relative_note(&params.may_depend_on);
    for (package, allowed) in &params.may_depend_on.value {
        let allowed = match allowed.is_empty() {
            true => "nothing else".to_string(),
            false => allowed.join(", "),
        };
        lines.push(format!("{package} may use {allowed}{from}"));
    }
    let from = relative_note(&params.forbidden);
    for pair in &params.forbidden.value {
        let target = match (&pair.to, &pair.external) {
            (Some(to), _) => to.clone(),
            (None, library) => format!("library {}", library.as_deref().unwrap_or_default()),
        };
        let indirect = if pair.indirect {
            ", also not through other packages"
        } else {
            ""
        };
        lines.push(format!(
            "{} may not use {target}{indirect}{from}",
            pair.from
        ));
    }
    if rule.id == "no_duplicate_code" {
        let names = if params.ignore_names {
            ", whatever its names and values"
        } else {
            ""
        };
        lines.push(format!("from {} tokens on{names}", params.min_tokens));
    }
    if params.test_only {
        lines.push("report production functions used only by tests".into());
    }
    if !params.entry_files.value.is_empty() {
        lines.push(format!(
            "entry files: {}",
            params.entry_files.value.join(", ")
        ));
    }
    if !params.entry_points.is_empty() {
        let entry_points = params.entry_points.join(", ");
        lines.push(format!("called from outside: {entry_points}"));
    }
    if rule.id == "no_internal_imports" {
        let names = policy.encapsulation.internal_names.join(", ");
        lines.push(format!("internal names: {names}"));
        if params.rust_public_signatures {
            lines
                .push("Rust public signatures cannot expose another crate’s internal types".into());
        }
        if params.rust_crate_items {
            lines.push("Rust pub(crate) items stay in their module".into());
        }
        if params.kotlin_internal {
            lines.push("Kotlin internal declarations".to_string());
        }
    }
    if !params.exclude.value.is_empty() {
        let excluded = params.exclude.value.join(", ");
        lines.push(format!(
            "not for {excluded}{}",
            relative_note(&params.exclude)
        ));
    }
    lines
}

fn boundary_settings(rule: &ResolvedRule, policy: &ResolvedPolicy) -> Vec<String> {
    let mut lines = Vec::new();
    let params = &rule.params;
    if params.indirect {
        lines.push("follow indirect paths".into());
    }
    if params.exhaustive {
        lines.push("require every production package to match a layer".into());
    }
    if params.skip_type_imports {
        lines.push("skip type-only imports".into());
    }
    if !params.only.is_empty() {
        lines.push(format!("only {}", params.only));
    }
    for (label, names) in [
        ("sibling parents", &params.parents.value),
        ("shared packages", &params.shared.value),
        ("project prefixes", &params.project_prefixes),
        ("ports", &params.ports.value),
    ] {
        if !names.is_empty() {
            lines.push(format!("{label}: {}", names.join(", ")));
        }
    }
    for target in &params.targets.value {
        let Some(name) = target.to.as_ref().or(target.external.as_ref()) else {
            continue;
        };
        let children = if target.include_children {
            " and their descendants"
        } else {
            ""
        };
        lines.push(format!(
            "{} may only be used by {}{children}",
            name,
            target.allow.join(", ")
        ));
    }
    if rule.id == "no_internal_imports" {
        for module in &policy.encapsulation.modules.value {
            let entries = module
                .packages
                .iter()
                .chain(&module.files)
                .cloned()
                .collect::<Vec<_>>();
            lines.push(format!(
                "public entries of {}: {}",
                module.root,
                entries.join(", ")
            ));
        }
    }
    lines
}

fn relative_note<T>(setting: &Scoped<T>) -> String {
    if setting.directory.as_os_str().is_empty() {
        String::new()
    } else {
        format!(
            " (paths are relative to {})",
            slash_path(&setting.directory)
        )
    }
}

fn manifest_rules(config: &crate::config::LoadedConfig) -> String {
    let policies = PolicyIndex::new(config.for_manifests());
    let settings = describe(&policies.for_everything(), None);
    format!("build_rules\n{settings}")
}

fn root_rules(policies: &PolicyIndex) -> String {
    let mut out = describe(&policies.for_everything(), None);
    let raw = &policies.config().raw;
    if raw.rules.is_empty() && !raw.build_rules.is_empty() {
        out.clear();
    }
    if !raw.build_rules.is_empty() {
        out.push_str(&manifest_rules(policies.config()));
    }
    for name in raw.build_configurations.keys() {
        out.push_str(&format!("build configuration {name}\n"));
    }
    if !raw.overrides.is_empty() || !policies.config().nested.is_empty() {
        out.push_str("Overrides or nested configs change this for some paths. Name a path to see its rules.\n");
    }
    out
}
