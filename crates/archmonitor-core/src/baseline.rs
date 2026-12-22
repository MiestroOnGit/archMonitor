//! Accept the findings a project already has, so only new ones fail the check.

use crate::report::{CheckReport, Finding};
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

const BASELINE_EXTENSION: &str = "baseline.json";
const BASELINE_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum BaselineError {
    #[error("baseline {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid baseline {path}: {message}")]
    Parse { path: PathBuf, message: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    version: u32,
    findings: Vec<BaselineEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BaselineEntry {
    #[serde(flatten)]
    key: FindingKey,
    /// How many findings share this key.
    count: usize,
}

/// What makes a finding the same one after unrelated edits. Line numbers and
/// measured values move, so they are not part of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct FindingKey {
    rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    package: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    type_name: Option<String>,
    message: String,
}

impl FindingKey {
    fn new(finding: &Finding) -> Self {
        // A finding about a whole package names one of its files, and which one
        // changes when files are added or renamed.
        let file = finding
            .file
            .as_deref()
            .filter(|_| !finding.is_about_package());
        Self {
            rule: finding.rule_id.clone(),
            file: file.map(slash_path),
            package: finding.package.clone(),
            type_name: finding.type_name.clone(),
            message: without_numbers(&finding.message),
        }
    }
}

impl Baseline {
    /// The baseline lives beside the config and shares its name, so each config
    /// has its own: `archmonitor.baseline.json` for `archmonitor.yaml`.
    pub fn path_for(config: &Path) -> PathBuf {
        config.with_extension(BASELINE_EXTENSION)
    }

    pub fn from_findings(findings: &[Finding]) -> Self {
        let mut counts: BTreeMap<FindingKey, usize> = BTreeMap::new();
        for finding in findings {
            *counts.entry(FindingKey::new(finding)).or_default() += 1;
        }
        Self {
            version: BASELINE_VERSION,
            findings: counts
                .into_iter()
                .map(|(key, count)| BaselineEntry { key, count })
                .collect(),
        }
    }

    /// Read a baseline. A file that does not exist means there is none.
    pub fn load(path: &Path) -> Result<Option<Self>, BaselineError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(io_error(path, source)),
        };
        let parse_error = |message| BaselineError::Parse {
            path: path.to_path_buf(),
            message,
        };
        let baseline: Self =
            serde_json::from_str(&text).map_err(|err| parse_error(err.to_string()))?;
        if baseline.version != BASELINE_VERSION {
            return Err(parse_error(format!(
                "unsupported version {}",
                baseline.version
            )));
        }
        Ok(Some(baseline))
    }

    pub fn save(&self, path: &Path) -> Result<(), BaselineError> {
        let mut text = serde_json::to_string_pretty(self).map_err(|err| BaselineError::Parse {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        text.push('\n');
        fs::write(path, text).map_err(|source| io_error(path, source))
    }

    /// Move accepted findings out of the report. Each entry accepts only as many
    /// findings as were recorded, so one more of the same kind still counts.
    pub fn apply(&self, report: &mut CheckReport) {
        let mut remaining: BTreeMap<&FindingKey, usize> = self
            .findings
            .iter()
            .map(|entry| (&entry.key, entry.count))
            .collect();
        let before = report.findings.len();
        report.findings.retain(
            |finding| match remaining.get_mut(&FindingKey::new(finding)) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    false
                }
                _ => true,
            },
        );
        report.baselined = before - report.findings.len();
        let fixed: usize = remaining.values().sum();
        if fixed > 0 {
            report.notes.push(format!(
                "{fixed} baseline finding(s) no longer occur; run `archmonitor baseline` to drop them"
            ));
        }
    }
}

fn io_error(path: &Path, source: std::io::Error) -> BaselineError {
    BaselineError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Replace free-standing numbers. Digits inside a name such as `api_v2` stay.
fn without_numbers(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut word = String::new();
    for ch in message.chars() {
        if is_word(ch) {
            word.push(ch);
        } else {
            push_word(&mut out, &word);
            word.clear();
            out.push(ch);
        }
    }
    push_word(&mut out, &word);
    out
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '/' | '-' | ':')
}

fn push_word(out: &mut String, word: &str) {
    if !word.is_empty() && word.chars().all(|ch| ch.is_ascii_digit()) {
        out.push('#');
    } else {
        out.push_str(word);
    }
}

#[cfg(test)]
mod tests {
    use super::without_numbers;

    #[test]
    fn only_free_standing_numbers_are_replaced() {
        assert_eq!(
            without_numbers("file src/v2.ts has 413 line(s); maximum is 400"),
            "file src/v2.ts has # line(s); maximum is #"
        );
        assert_eq!(without_numbers("p1 -> p2"), "p1 -> p2");
    }
}
