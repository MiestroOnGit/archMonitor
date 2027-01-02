//! `archmonitor:ignore` comments in source files.
//!
//! A comment such as `// archmonitor:ignore no_nested_types -- mirrors the wire
//! format` accepts the finding on its line or on the item below it. With
//! `archmonitor:ignore-file` it accepts the findings of the whole file.
//!
//! The examples stand inside sentences on purpose. At the start of a comment
//! line they would be suppressions of this file, and the self-check would report
//! that they match no finding.

mod item;

use crate::config::{LoadedConfig, BUILTIN_RULE_IDS, CHANGE_RULE_IDS};
use crate::graph::ArchGraph;
use crate::report::{CheckReport, Finding};
use archmonitor_plugin_api::{
    slash_path, LanguageFrontend, ParseDiagnostic, SourceComment, SourceFile,
};
use item::lines_of_next_item;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const MARKER: &str = "archmonitor:ignore";
const COMMENT_STARTS: &[&str] = &["//", "/*", "*", "#", "<!--"];
/// Characters of comment markers, including `///`, `//!`, and `/**`.
const COMMENT_MARKERS: &[char] = &['/', '*', '!', '#', '<', '-', ' ', '\t'];

/// A suppression comment, to tell new ones from those that were there before.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Comment {
    pub(crate) file: PathBuf,
    /// The rules and the reason, without the comment markers.
    pub(crate) text: String,
    pub(crate) line: u32,
}

struct Suppression {
    text: String,
    rules: Vec<String>,
    /// Line of the comment.
    line: u32,
    used: Cell<bool>,
    /// `None` covers the whole file.
    lines: Option<RangeInclusive<u32>>,
}

/// The suppression comments of all files.
pub(crate) struct Suppressions(HashMap<PathBuf, Vec<Suppression>>);

impl Suppressions {
    /// Read the comments, and report the ones that are not valid. An invalid
    /// comment suppresses nothing.
    pub(crate) fn read<'a>(
        files: impl IntoIterator<Item = &'a SourceFile>,
        frontends: &[Box<dyn LanguageFrontend>],
        diagnostics: &mut Vec<ParseDiagnostic>,
    ) -> Self {
        let mut by_file = HashMap::new();
        for file in files
            .into_iter()
            .filter(|file| file.contents.contains(MARKER))
        {
            let frontend = frontends.iter().find(|item| item.id() == file.language);
            let comments = frontend
                .and_then(|frontend| frontend.comments(file))
                .unwrap_or_else(|| comments_in_text(&file.contents));
            let found = read_file(file, &comments, diagnostics);
            by_file.insert(file.relative_path.clone(), found);
        }
        Self(by_file)
    }

    /// Whether a comment accepts findings of `rule` at this place.
    pub(crate) fn cover(&self, rule: &str, file: &Path, line: u32) -> bool {
        let mut items = self.0.get(file).into_iter().flatten();
        items.any(|item| item.covers(rule, Some(line)))
    }

    /// The comments about `rule`, each with those of the places that it covers.
    pub(crate) fn about<T: Clone>(
        &self,
        rule: &str,
        places: &[((&Path, u32), T)],
    ) -> Vec<(Comment, Vec<T>)> {
        let items = self.0.iter();
        let items = items.flat_map(|(file, items)| items.iter().map(move |item| (file, item)));
        let about = items.filter(|(_, item)| item.rules.iter().any(|other| other == rule));
        about
            .map(|(file, item)| {
                let covers =
                    |(path, line): (&Path, u32)| path == file && item.covers(rule, Some(line));
                let covered = places.iter().filter(|(place, _)| covers(*place));
                (
                    item.comment(file),
                    covered.map(|(_, it)| it.clone()).collect(),
                )
            })
            .collect()
    }

    pub(crate) fn comments(&self) -> Vec<Comment> {
        let items = self.0.iter();
        let mut comments: Vec<Comment> = items
            .flat_map(|(file, items)| items.iter().map(|item| item.comment(file)))
            .collect();
        comments.sort();
        comments
    }

    /// Take out the findings that a comment accepts, each with its comment.
    pub(crate) fn apply(
        &self,
        report: &mut CheckReport,
        config: &LoadedConfig,
        graph: &ArchGraph,
    ) -> Vec<(Finding, Comment)> {
        let mut accepted = Vec::new();
        report.findings.retain(|finding| {
            let mut comments = places_of(graph, finding)
                .into_iter()
                .filter_map(|(file, line)| {
                    let mut items = self.0.get(file)?.iter();
                    let item = items.find(|item| item.accepts(&finding.rule_id, line))?;
                    Some(item.comment(file))
                });
            let comment = comments.next();
            // The other ones are in use as well.
            comments.for_each(drop);
            let is_open = comment.is_none();
            accepted.extend(comment.map(|comment| (finding.clone(), comment)));
            is_open
        });
        report.suppressed = accepted.len();
        report.notes.extend(unused_notes(&self.0, config));
        accepted
    }
}

/// Where a comment accepts the finding. Duplicate code is at each of the copies, because
/// the one that the finding names changes with the others.
fn places_of<'a>(graph: &'a ArchGraph, finding: &'a Finding) -> Vec<(&'a Path, Option<u32>)> {
    if finding.is_about_package() {
        let files = files_of_package(graph, finding).into_iter();
        return files.map(|file| (file, finding.line)).collect();
    }
    let own = finding.file.as_deref().map(|file| (file, finding.line));
    let copies = finding
        .related
        .iter()
        .filter(|_| !finding.copied_code.is_empty());
    let copies = copies.map(|copy| (copy.file.as_path(), copy.line));
    own.into_iter().chain(copies).collect()
}

/// A finding about a package names one of its files. A comment in any of them
/// counts, because adding or renaming a file changes which one is named.
fn files_of_package<'a>(graph: &'a ArchGraph, finding: &Finding) -> Vec<&'a Path> {
    let packages = graph.packages.values();
    packages
        .filter(|package| Some(&package.name) == finding.package.as_ref())
        .flat_map(|package| graph.shared_packages(&package.id))
        .flat_map(|package| package.files.iter().map(PathBuf::as_path))
        .collect()
}

/// Name the comments that suppress nothing. The finding is gone, or the comment
/// is in the wrong place. A rule that is off has no findings to compare with, and one
/// about changes has them only until the change is merged.
fn unused_notes(
    by_file: &HashMap<PathBuf, Vec<Suppression>>,
    config: &LoadedConfig,
) -> BTreeSet<String> {
    let is_configured = |id: &String| {
        !CHANGE_RULE_IDS.contains(&id.as_str())
            && (config.rule_maps().any(|rules| rules.contains_key(id))
                || config.raw.build_rules.contains_key(id))
    };
    let all = by_file
        .iter()
        .flat_map(|(file, items)| items.iter().map(move |item| (file, item)));
    all.filter(|(_, item)| !item.used.get() && item.rules.iter().any(is_configured))
        .map(|(file, item)| {
            format!(
                "{MARKER} at {}:{} matches no finding",
                slash_path(file),
                item.line
            )
        })
        .collect()
}

impl Suppression {
    fn comment(&self, file: &Path) -> Comment {
        Comment {
            file: file.to_path_buf(),
            text: self.text.clone(),
            line: self.line,
        }
    }

    fn accepts(&self, rule: &str, line: Option<u32>) -> bool {
        let covers = self.covers(rule, line);
        self.used.set(self.used.get() || covers);
        covers
    }

    fn covers(&self, rule: &str, line: Option<u32>) -> bool {
        let line_matches = match (&self.lines, line) {
            (None, _) => true,
            (Some(lines), Some(line)) => lines.contains(&line),
            (Some(_), None) => false,
        };
        line_matches && self.rules.iter().any(|item| item == rule)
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
                text: marker.text.trim().to_string(),
                rules,
                line: marker.line,
                used: Cell::new(false),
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
