//! `archmonitor:ignore` comments in source files.
//!
//! ```text
//! // archmonitor:ignore no_nested_types -- mirrors the wire format
//! // archmonitor:ignore-file max_lines_per_file -- generated table
//! ```

mod item;

use crate::config::BUILTIN_RULE_IDS;
use crate::report::{CheckReport, Finding};
use archmonitor_plugin_api::{LanguageFrontend, ParseDiagnostic, SourceComment, SourceFile};
use item::lines_of_next_item;
use std::collections::{BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::path::Path;

const MARKER: &str = "archmonitor:ignore";
const COMMENT_STARTS: &[&str] = &["//", "/*", "*", "#", "<!--"];
/// Characters of comment markers, including `///`, `//!`, and `/**`.
const COMMENT_MARKERS: &[char] = &['/', '*', '!', '#', '<', '-', ' ', '\t'];

struct Suppression {
    rules: Vec<String>,
    /// `None` covers the whole file.
    lines: Option<RangeInclusive<u32>>,
}

/// Drop the findings that a comment accepts, and report comments that are not
/// valid. An invalid comment suppresses nothing.
pub(crate) fn apply(
    report: &mut CheckReport,
    files: &[SourceFile],
    frontends: &[Box<dyn LanguageFrontend>],
) {
    let mut by_file: HashMap<&Path, Vec<Suppression>> = HashMap::new();
    for file in files.iter().filter(|file| file.contents.contains(MARKER)) {
        let frontend = frontends.iter().find(|item| item.id() == file.language);
        let comments = frontend
            .and_then(|frontend| frontend.comments(file))
            .unwrap_or_else(|| comments_in_text(&file.contents));
        let found = read_file(file, &comments, &mut report.diagnostics);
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
        let line_matches = match (&self.lines, finding.line) {
            (None, _) => true,
            (Some(lines), Some(line)) => lines.contains(&line),
            (Some(_), None) => false,
        };
        line_matches && self.rules.contains(&finding.rule_id)
    }
}

fn read_file(
    file: &SourceFile,
    comments: &[SourceComment],
    diagnostics: &mut Vec<ParseDiagnostic>,
) -> Vec<Suppression> {
    let markers: Vec<Marker<'_>> = comments.iter().flat_map(markers).collect();
    let alone = comments.iter().filter(|comment| !comment.beside_code);
    let alone: BTreeSet<u32> = alone
        .flat_map(|comment| (comment.line..).take(comment.text.lines().count()))
        .collect();
    let mut found = Vec::new();
    for marker in &markers {
        match parse_comment(marker.text) {
            Ok((rules, whole_file)) => found.push(Suppression {
                rules,
                lines: (!whole_file).then(|| covered_lines(file, &alone, marker)),
            }),
            Err(message) => diagnostics.push(ParseDiagnostic {
                file: file.relative_path.clone(),
                line: Some(marker.line),
                message,
            }),
        }
    }
    found
}

struct Marker<'a> {
    /// What follows the marker.
    text: &'a str,
    line: u32,
    beside_code: bool,
}

/// The markers of one comment. A marker counts only right after the start of a
/// comment line, so prose that mentions it does nothing.
fn markers(comment: &SourceComment) -> Vec<Marker<'_>> {
    let lines = (comment.line..).zip(comment.text.lines());
    lines
        .filter_map(|(line, text)| {
            let (before, text) = text.split_once(MARKER)?;
            before
                .chars()
                .all(|ch| COMMENT_MARKERS.contains(&ch))
                .then_some(Marker {
                    text,
                    line,
                    beside_code: comment.beside_code,
                })
        })
        .collect()
}

/// Comments of a language whose frontend does not report them. A string can be
/// mistaken for one.
fn comments_in_text(source: &str) -> Vec<SourceComment> {
    let mut found = Vec::new();
    for (line, text) in (1..).zip(source.lines()) {
        let Some((before, after)) = text.split_once(MARKER) else {
            continue;
        };
        let before = before.trim();
        let start = COMMENT_STARTS
            .iter()
            .find(|start| before.ends_with(**start));
        if let Some(start) = start {
            found.push(SourceComment {
                text: format!("{start} {MARKER}{after}"),
                line,
                beside_code: before.len() > start.len(),
            });
        }
    }
    found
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
/// the item below it, past any other comments.
fn covered_lines(
    file: &SourceFile,
    alone: &BTreeSet<u32>,
    marker: &Marker<'_>,
) -> RangeInclusive<u32> {
    if marker.beside_code {
        marker.line..=marker.line
    } else {
        lines_of_next_item(&file.contents, marker.line, alone)
    }
}
