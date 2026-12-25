//! Accept the findings a project already has, so only new ones fail the check.

mod accepted;
mod moved;
mod records;

use crate::config::Growth;
use crate::report::{CheckReport, Finding};
use accepted::AcceptedFindings;
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

const BASELINE_EXTENSION: &str = "baseline.json";
/// Version 2 tells functions apart by their scope. A reader of version 1 would miss it.
const BASELINE_VERSION: u32 = 2;
const OLDEST_VERSION: u32 = 1;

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
    /// What the rule measured for each of them, in ascending order. Empty for a
    /// rule without a limit, and in a baseline of 0.6.0 or earlier.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    values: Vec<u64>,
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
    /// The dependencies of an accepted cycle. The message names only one path
    /// through them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<String>,
    /// The types and functions around a function. Last, so that functions which
    /// differ in nothing else are next to each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
}

impl FindingKey {
    fn new(finding: &Finding) -> Self {
        if !finding.dependencies.is_empty() {
            return Self {
                rule: finding.rule_id.clone(),
                file: None,
                package: None,
                type_name: None,
                message: "package cycle".into(),
                dependencies: finding.dependencies.clone(),
                scope: None,
            };
        }
        // A finding about a whole package names one of its files, and one about a
        // path names its first import. Which one that is changes when files are
        // added or renamed.
        let file = finding
            .file
            .as_deref()
            .filter(|_| !finding.names_an_example());
        Self {
            rule: finding.rule_id.clone(),
            file: file.map(slash_path),
            package: finding.package.clone(),
            type_name: finding.type_name.clone(),
            message: without_numbers(&finding.message),
            dependencies: Vec::new(),
            scope: finding.scope.clone(),
        }
    }
}

impl FindingKey {
    /// Whether a lower value is worse.
    fn breaks_a_minimum(&self) -> bool {
        self.rule == "min_interface_implementations"
    }

    /// Read an entry that an earlier version wrote as the current one words it.
    fn upgrade(&mut self) {
        // Functions used to be recorded as types.
        if self.message.starts_with("function ") {
            self.type_name = None;
        }
        self.message = self.message.replace(" from its source root;", ";");
    }
}

impl Baseline {
    /// The baseline lives beside the config and shares its name, so each config
    /// has its own: `archmonitor.baseline.json` for `archmonitor.yaml`.
    pub fn path_for(config: &Path) -> PathBuf {
        config.with_extension(BASELINE_EXTENSION)
    }

    pub fn from_findings(findings: &[Finding]) -> Self {
        let mut entries: BTreeMap<FindingKey, (usize, Vec<u64>)> = BTreeMap::new();
        for finding in findings {
            let (count, values) = entries.entry(FindingKey::new(finding)).or_default();
            *count += 1;
            values.extend(finding.value);
        }
        Self {
            version: BASELINE_VERSION,
            findings: entries
                .into_iter()
                .map(|(key, (count, mut values))| {
                    values.sort_unstable();
                    BaselineEntry { key, count, values }
                })
                .collect(),
        }
    }

    /// What either of the two accepts. They can hold the same findings.
    pub fn or(mut self, other: &Self) -> Self {
        for entry in &other.findings {
            let mut known = self.findings.iter_mut();
            match known.find(|known| known.key == entry.key) {
                Some(known) if known.count >= entry.count => {}
                Some(known) => known.clone_from(entry),
                None => self.findings.push(entry.clone()),
            }
        }
        self
    }

    /// Record the findings again. One that this baseline accepts although it got worse
    /// keeps its recorded value, so that the allowance does not start over. Returns
    /// how many there are, too. Without a limit on growth there is no allowance to keep.
    pub fn renewed(&self, findings: &[Finding], growth: Growth) -> (Self, usize) {
        if growth == Growth::Any {
            return (Self::from_findings(findings), 0);
        }
        let entries: Vec<_> = self.findings.iter().collect();
        let mut accepted = AcceptedFindings::new(&entries, growth);
        accepted.accept(&mut findings.to_vec());
        let mut findings = findings.to_vec();
        let mut kept = 0;
        for (finding, recorded) in findings.iter_mut().zip(accepted.recorded()) {
            let lower_is_worse = FindingKey::new(finding).breaks_a_minimum();
            let is_worse = |recorded: &u64| match finding.value {
                Some(value) if lower_is_worse => value < *recorded,
                Some(value) => value > *recorded,
                None => false,
            };
            if recorded.as_ref().is_some_and(is_worse) {
                finding.value = *recorded;
                kept += 1;
            }
        }
        (Self::from_findings(&findings), kept)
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
        let mut baseline: Self =
            serde_json::from_str(&text).map_err(|err| parse_error(err.to_string()))?;
        if !(OLDEST_VERSION..=BASELINE_VERSION).contains(&baseline.version) {
            return Err(parse_error(format!(
                "unsupported version {}",
                baseline.version
            )));
        }
        let has_values = baseline.findings.iter().any(|it| !it.values.is_empty());
        if baseline.version == OLDEST_VERSION && has_values {
            // No release wrote such a file. It names functions in another way.
            return Err(parse_error(
                "a development version wrote it; delete it and run `archmonitor baseline`".into(),
            ));
        }
        for entry in &mut baseline.findings {
            entry.key.upgrade();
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
    /// findings as were recorded, so one more of the same kind still counts, and
    /// one that got worse than `baseline_growth` allows does too.
    pub fn apply(&self, report: &mut CheckReport) {
        let mut cycles = AcceptedCycles::new(&self.findings, "not in the baseline");
        let entries: Vec<_> = self.entries_without_cycles().collect();
        let mut limits = AcceptedFindings::new(&entries, report.baseline_growth);
        let accepted = accept(&mut report.findings, &mut limits, &mut cycles);
        report.baselined = drop_accepted(&mut report.findings, &accepted);
        report.notes.extend(limits.notes());
        report.notes.extend(cycles.note());
    }

    /// Say for each finding whether this baseline accepts it.
    pub(crate) fn accepted(&self, findings: &[Finding], growth: Growth) -> Vec<bool> {
        let mut cycles = AcceptedCycles::new(&self.findings, "");
        let entries: Vec<_> = self.entries_without_cycles().collect();
        let mut limits = AcceptedFindings::new(&entries, growth);
        accept(&mut findings.to_vec(), &mut limits, &mut cycles)
    }

    /// Drop the findings that the code had before a change, where `self` holds
    /// those and `recorded` is the baseline from before it.
    pub(crate) fn drop_known(
        &self,
        findings: &mut Vec<Finding>,
        recorded: &Self,
        growth: Growth,
    ) -> usize {
        let accepted = self.known(findings, recorded, growth);
        drop_accepted(findings, &accepted)
    }

    /// Say for each finding whether `drop_known` drops it.
    fn known(&self, findings: &mut [Finding], recorded: &Self, growth: Growth) -> Vec<bool> {
        let mut cycles = AcceptedCycles::new(&self.findings, "new in this change");
        let mut limits =
            AcceptedFindings::before_change(&self.findings, &recorded.findings, growth);
        accept(findings, &mut limits, &mut cycles)
    }

    /// Say which of `findings` the code had before a change, once `drop_known` has
    /// dropped what it had of `others`.
    pub(crate) fn known_beside(
        &self,
        others: &[Finding],
        findings: &[Finding],
        recorded: &Self,
        growth: Growth,
    ) -> Vec<bool> {
        let mut cycles = AcceptedCycles::new(&self.findings, "");
        let mut limits =
            AcceptedFindings::before_change(&self.findings, &recorded.findings, growth);
        accept(&mut others.to_vec(), &mut limits, &mut cycles);
        accept(&mut findings.to_vec(), &mut limits, &mut cycles)
    }

    fn entries_without_cycles(&self) -> impl Iterator<Item = &BaselineEntry> {
        let entries = self.findings.iter();
        entries.filter(|entry| entry.key.dependencies.is_empty())
    }
}

/// Say for each finding whether it is accepted, and word those that are not.
fn accept(
    findings: &mut [Finding],
    limits: &mut AcceptedFindings,
    cycles: &mut AcceptedCycles,
) -> Vec<bool> {
    let mut accepted = limits.accept(findings);
    for (finding, accepted) in findings.iter_mut().zip(&mut accepted) {
        if !finding.dependencies.is_empty() {
            *accepted = cycles.accept(finding);
        }
    }
    accepted
}

/// Drop the accepted findings, and return how many there were.
fn drop_accepted(findings: &mut Vec<Finding>, accepted: &[bool]) -> usize {
    let before = findings.len();
    let mut accepted = accepted.iter();
    findings.retain(|_| !accepted.next().is_some_and(|accepted| *accepted));
    before - findings.len()
}

/// The dependencies that the baseline accepts as parts of cycles. Cycles merge
/// and fall apart as packages change, so they are compared by dependency.
struct AcceptedCycles<'a> {
    accepted: BTreeSet<&'a str>,
    seen: BTreeSet<String>,
    /// What to call the dependencies that it does not accept.
    others: &'static str,
}

impl<'a> AcceptedCycles<'a> {
    fn new(entries: &'a [BaselineEntry], others: &'static str) -> Self {
        let dependencies = entries.iter().flat_map(|entry| &entry.key.dependencies);
        Self {
            accepted: dependencies.map(String::as_str).collect(),
            seen: BTreeSet::new(),
            others,
        }
    }

    /// Accept a cycle that consists of accepted dependencies only. Otherwise say
    /// which ones are new, because the message may show an accepted path.
    fn accept(&mut self, finding: &mut Finding) -> bool {
        self.seen.extend(finding.dependencies.iter().cloned());
        let dependencies = finding.dependencies.iter().map(String::as_str);
        let (known, new): (Vec<&str>, Vec<&str>) =
            dependencies.partition(|dependency| self.accepted.contains(dependency));
        if !known.is_empty() && !new.is_empty() {
            let new = new.join(", ");
            finding
                .message
                .push_str(&format!("; {}: {new}", self.others));
            return false;
        }
        new.is_empty()
    }

    fn note(&self) -> Option<String> {
        let accepted = self.accepted.iter();
        let fixed = accepted.filter(|item| !self.seen.contains(**item)).count();
        (fixed > 0).then(|| {
            format!(
                "{fixed} accepted dependencies are on no cycle any more; run `archmonitor baseline` to drop them"
            )
        })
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
