mod json;
mod sarif;
mod text;

use crate::config::{Growth, Severity};
use crate::discovery::Excluded;
use archmonitor_plugin_api::{ParseDiagnostic, UnresolvedDependency};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Finding {
    pub rule_id: String,
    pub severity: Severity,
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
    pub package: Option<String>,
    pub type_name: Option<String>,
    /// The types and functions around the function that the finding is about.
    #[serde(skip)]
    pub scope: Option<String>,
    /// What the rule measured, for a rule with a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    /// The limit that `value` breaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// Other places that explain the finding, such as each import of a cycle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedLocation>,
    /// Every dependency that takes part in a cycle, as `from -> to`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
}

impl Finding {
    pub(crate) fn measured(mut self, value: u64, limit: u64) -> Self {
        self.value = Some(value);
        self.limit = Some(limit);
        self
    }

    /// Whether the finding is about a package as a whole. Its file is then only
    /// an example.
    pub(crate) fn is_about_package(&self) -> bool {
        self.package.is_some() && self.type_name.is_none() && self.line.is_none()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelatedLocation {
    pub file: PathBuf,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CheckReport {
    /// Number of source files the rules looked at.
    #[serde(default)]
    pub files_checked: usize,
    /// Number of source files that `exclude` kept out of the check one by one.
    /// Those in an excluded directory are not counted.
    #[serde(default)]
    pub files_excluded: usize,
    /// Number of directories that `exclude` kept the check out of.
    #[serde(default)]
    pub directories_excluded: usize,
    /// Findings accepted by the baseline.
    #[serde(default)]
    pub baselined: usize,
    /// Findings accepted by a comment in the source.
    #[serde(default)]
    pub suppressed: usize,
    pub findings: Vec<Finding>,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub notes: Vec<String>,
    /// The excluded directories and source files, which only the text report names.
    #[serde(skip)]
    pub excluded: Excluded,
    /// How much worse the config lets a finding of the baseline get.
    #[serde(skip)]
    pub baseline_growth: Growth,
}

impl CheckReport {
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .count()
    }

    pub fn warn_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Warn)
            .count()
            + self.diagnostics.len()
    }
}

/// How much of the dependency record the text report prints. JSON always has all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextDetail {
    #[default]
    Findings,
    /// Also list every external and unresolved import, and every excluded
    /// directory and source file.
    Verbose,
}

pub fn render_report(report: &CheckReport, format: OutputFormat, detail: TextDetail) -> String {
    match format {
        OutputFormat::Text => text::render_text(report, detail),
        OutputFormat::Json => json::render_json(report),
        OutputFormat::Sarif => sarif::render_sarif(report),
    }
}

pub(crate) fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Off => "off",
    }
}

pub(crate) fn location_label(file: Option<&Path>, line: Option<u32>) -> String {
    match (file, line) {
        (Some(file), Some(line)) => format!("{}:{}", file.display(), line),
        (Some(file), None) => file.display().to_string(),
        _ => "-".into(),
    }
}

pub(crate) fn subject_label(package: Option<&str>, type_name: Option<&str>) -> Option<String> {
    match (package, type_name) {
        (Some(package), Some(type_name)) => Some(format!("package {package} type {type_name}")),
        (Some(package), None) => Some(format!("package {package}")),
        (None, Some(type_name)) => Some(format!("type {type_name}")),
        (None, None) => None,
    }
}
