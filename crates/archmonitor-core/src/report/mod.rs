mod json;
mod sarif;
mod text;

use crate::config::Severity;
use archmonitor_plugin_api::{ParseDiagnostic, UnresolvedDependency};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub rule_id: String,
    pub severity: Severity,
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
    pub package: Option<String>,
    pub type_name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CheckReport {
    pub findings: Vec<Finding>,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub notes: Vec<String>,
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

pub fn render_report(report: &CheckReport, format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => text::render_text(report),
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
