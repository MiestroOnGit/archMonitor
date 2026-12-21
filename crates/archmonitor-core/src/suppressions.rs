//! `archmonitor:ignore` comments in source files.
//!
//! ```text
//! // archmonitor:ignore no_nested_types -- mirrors the wire format
//! // archmonitor:ignore-file max_lines_per_file -- generated table
//! ```

use crate::config::BUILTIN_RULE_IDS;
use crate::report::{CheckReport, Finding};
use archmonitor_plugin_api::{ParseDiagnostic, SourceFile};
use std::collections::HashMap;
use std::path::Path;

const MARKER: &str = "archmonitor:ignore";
const COMMENT_STARTS: &[&str] = &["//", "/*", "*", "#", "<!--"];

struct Suppression {
    rules: Vec<String>,
    /// `None` covers the whole file.
    line: Option<u32>,
}

/// Drop the findings that a comment accepts, and report comments that are not
/// valid. An invalid comment suppresses nothing.
pub(crate) fn apply(report: &mut CheckReport, files: &[SourceFile]) {
    let mut by_file: HashMap<&Path, Vec<Suppression>> = HashMap::new();
    for file in files.iter().filter(|file| file.contents.contains(MARKER)) {
        let found = read_file(file, &mut report.diagnostics);
        by_file.insert(&file.relative_path, found);
    }
    let before = report.findings.len();
    report.findings.retain(|finding| {
        let suppressions = finding.file.as_deref().and_then(|file| by_file.get(file));
        !suppressions.is_some_and(|items| items.iter().any(|item| item.covers(finding)))
    });
    report.suppressed = before - report.findings.len();
}

impl Suppression {
    fn covers(&self, finding: &Finding) -> bool {
        let line_matches = self.line.is_none() || self.line == finding.line;
        line_matches && self.rules.contains(&finding.rule_id)
    }
}

fn read_file(file: &SourceFile, diagnostics: &mut Vec<ParseDiagnostic>) -> Vec<Suppression> {
    let lines: Vec<&str> = file.contents.lines().collect();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(comment) = marker_comment(line) else {
            continue;
        };
        match parse_comment(comment.text) {
            Ok((rules, whole_file)) => found.push(Suppression {
                rules,
                line: (!whole_file).then(|| covered_line(&lines, index, comment.alone)),
            }),
            Err(message) => diagnostics.push(ParseDiagnostic {
                file: file.relative_path.clone(),
                line: Some(index as u32 + 1),
                message,
            }),
        }
    }
    found
}

struct MarkerComment<'a> {
    /// What follows the marker.
    text: &'a str,
    /// The comment has the line to itself.
    alone: bool,
}

/// The marker counts only right after the start of a comment, so prose and
/// strings that mention it do nothing.
fn marker_comment(line: &str) -> Option<MarkerComment<'_>> {
    let (before, text) = line.split_once(MARKER)?;
    let before = before.trim();
    let code = COMMENT_STARTS
        .iter()
        .find_map(|start| before.strip_suffix(start))?;
    Some(MarkerComment {
        text,
        alone: code.trim().is_empty(),
    })
}

fn parse_comment(text: &str) -> Result<(Vec<String>, bool), String> {
    let (text, whole_file) = match text.strip_prefix("-file") {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let text = text.trim().trim_end_matches("*/").trim_end_matches("-->");
    let (rules, reason) = text.split_once("--").unwrap_or((text, ""));
    if reason.trim().is_empty() {
        return Err(format!(
            "{MARKER} needs a reason: `{MARKER} <rule> -- <reason>`"
        ));
    }
    let rules: Vec<String> = rules
        .split([',', ' '])
        .filter(|rule| !rule.is_empty())
        .map(str::to_string)
        .collect();
    if rules.is_empty() {
        return Err(format!("{MARKER} needs a rule id"));
    }
    match rules
        .iter()
        .find(|rule| !BUILTIN_RULE_IDS.contains(&rule.as_str()))
    {
        Some(unknown) => Err(format!("{MARKER} names unknown rule '{unknown}'")),
        None => Ok((rules, whole_file)),
    }
}

/// A comment beside code covers its own line. A comment on its own line covers
/// the next line, past any other suppression comments.
fn covered_line(lines: &[&str], index: usize, alone: bool) -> u32 {
    if !alone {
        return index as u32 + 1;
    }
    let next = lines
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, line)| !marker_comment(line).is_some_and(|comment| comment.alone));
    next.map_or(index + 1, |(next, _)| next + 1) as u32
}
