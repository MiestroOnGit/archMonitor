//! Match the findings and comments of two checks.

use super::{Accepted, Comparison};
use crate::baseline::Baseline;
use crate::config::{load_config, ConfigError, Growth};
use crate::facade::path_comments::paths_without_new_comments;
use crate::facade::{resolved_config_path, CheckOptions, Checked, FacadeError};
use crate::report::{Change, Finding};
use crate::suppressions::Comment;
use archmonitor_plugin_api::slash_path;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// Whether the options lead to a config. One that is there but wrong is an error.
pub(super) fn has_config(options: &CheckOptions) -> Result<bool, FacadeError> {
    let path = resolved_config_path(options);
    if path.as_ref().is_some_and(|path| !path.exists()) {
        return Ok(false);
    }
    match load_config(&options.project_root, path.as_deref()) {
        Ok(_) => Ok(true),
        Err(ConfigError::NotFound(_)) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Let a finding of the old code name the file as the new code does.
pub(super) fn follow_rename(finding: &mut Finding, renames: &HashMap<PathBuf, PathBuf>) {
    let related = finding.related.iter_mut().map(|item| &mut item.file);
    for file in finding.file.iter_mut().chain(related) {
        if let Some(new) = renames.get(file) {
            finding.message = with_path(&finding.message, &slash_path(file), &slash_path(new));
            file.clone_from(new);
        }
    }
    for code in [&mut finding.copied_code, &mut finding.joined_code] {
        let files = std::mem::take(code).into_iter();
        let files = files.map(|(file, code)| (renames.get(&file).cloned().unwrap_or(file), code));
        *code = files.collect();
    }
}

/// Replace the path `old` in a message, and not the end or the start of a longer one.
fn with_path(message: &str, old: &str, new: &str) -> String {
    let is_in_path = |ch: char| ch.is_alphanumeric() || "_-/".contains(ch);
    let mut out = String::new();
    let mut rest = message;
    while let Some(at) = rest.find(old) {
        let (before, after) = (&rest[..at], &rest[at + old.len()..]);
        let is_start = !before.ends_with(|ch: char| is_in_path(ch) || ch == '.');
        // A sentence can end with a path.
        let is_longer = after
            .strip_prefix('.')
            .unwrap_or(after)
            .starts_with(is_in_path);
        out.push_str(before);
        out.push_str(if is_start && !is_longer { new } else { old });
        rest = after;
    }
    out + rest
}

/// Whether two checks of the same code found the same thing. The message of a
/// limit names the limit, which each config sets in its own way.
pub(super) fn is_same_finding(left: &Finding, right: &Finding) -> bool {
    if left.rule_id != right.rule_id || left.dependencies != right.dependencies {
        return false;
    }
    let is_worded_alike = !left.dependencies.is_empty()
        || (left.value.is_some() && right.value.is_some())
        || left.message == right.message;
    is_worded_alike
        && (&left.file, left.line) == (&right.file, right.line)
        && (&left.package, &left.type_name) == (&right.package, &right.type_name)
}

/// The findings that are new or got worse, and that only a comment of the change
/// accepts. Those of the old rules come first, because the new ones may not have them.
pub(super) fn hidden_by_comments(
    old: Option<&Comparison>,
    new: &Comparison,
    recorded: &Accepted,
) -> Vec<Finding> {
    let mut hidden: Vec<Finding> = Vec::new();
    for comparison in old.into_iter().chain([new]) {
        let known = known_behind_comments(comparison, recorded);
        let added = added_comments(comparison, &known);
        for ((finding, comment), is_known) in comparison.after.accepted.iter().zip(&known) {
            let is_listed = hidden.iter().any(|other| is_same_finding(finding, other));
            // A path counts by itself, because one comment accepts many of them.
            if !finding.accepts_path && !is_known && added.contains(comment) && !is_listed {
                hidden.push(finding.clone());
            }
        }
        for finding in hidden_paths(comparison, recorded) {
            if !hidden.iter().any(|other| is_same_path(&finding, other)) {
                hidden.push(finding);
            }
        }
    }
    let hidden = hidden.into_iter();
    hidden
        .map(|finding| finding.hidden_by(Change::Ignored, "a new comment accepts it"))
        .collect()
}

/// The new forbidden paths that only a comment of the change accepts.
fn hidden_paths(comparison: &Comparison, recorded: &Accepted) -> Vec<Finding> {
    let (before, after) = (&comparison.before, &comparison.after);
    let Some((old, mut new)) = paths_without_new_comments(before, after, &comparison.names) else {
        return Vec::new();
    };
    let old = Baseline::from_findings(&old);
    old.drop_known(&mut new, &recorded.baseline, recorded.growth);
    let open = &after.report.findings;
    new.retain(|finding| !open.iter().any(|other| is_same_path(finding, other)));
    new
}

/// Whether two findings name the same ends of a path, whatever its way.
fn is_same_path(left: &Finding, right: &Finding) -> bool {
    (&left.rule_id, &left.package, &left.message)
        == (&right.rule_id, &right.package, &right.message)
}

/// Whether the old code had each finding that a comment accepts now. One that a
/// comment accepted then may have grown, and any other only within the allowance.
fn known_behind_comments(comparison: &Comparison, recorded: &Accepted) -> Vec<bool> {
    let (before, after) = (&comparison.before, &comparison.after);
    let behind_comments = |checked: &Checked| -> Vec<Finding> {
        let accepted = checked.accepted.iter();
        accepted.map(|(finding, _)| finding.clone()).collect()
    };
    let accepted = behind_comments(after);
    let was_accepted =
        Baseline::from_findings(&behind_comments(before)).accepted(&accepted, Growth::Any);
    // An old finding without a comment that still has none is no reason to accept another.
    let was_open = Baseline::from_findings(&before.report.findings).known_beside(
        &after.report.findings,
        &accepted,
        &recorded.baseline,
        recorded.growth,
    );
    let pairs = was_accepted.into_iter().zip(was_open);
    pairs.map(|(accepted, open)| accepted || open).collect()
}

/// The comments that the old code does not have. Of several with the same text in
/// one file, the new ones are those that accept what it did not have.
fn added_comments<'a>(comparison: &'a Comparison, known: &[bool]) -> BTreeSet<&'a Comment> {
    let (before, after) = (&comparison.before, &comparison.after);
    let accepts = |wanted: bool| -> BTreeSet<&Comment> {
        let accepted = after.accepted.iter().zip(known);
        let accepted = accepted.filter(|(_, is_known)| **is_known == wanted);
        accepted.map(|((_, comment), _)| comment).collect()
    };
    let (accepts_known, accepts_new) = (accepts(true), accepts(false));

    let mut left: BTreeMap<_, usize> = BTreeMap::new();
    for comment in &before.comments {
        *left.entry((&comment.file, &comment.text)).or_default() += 1;
    }
    let mut comments: Vec<&Comment> = after.comments.iter().collect();
    comments.sort_by_key(|comment| {
        let is_in_use = accepts_known.contains(comment);
        (!is_in_use, accepts_new.contains(comment))
    });
    let mut added = BTreeSet::new();
    for comment in comments {
        match left.get_mut(&(&comment.file, &comment.text)) {
            Some(count) if *count > 0 => *count -= 1,
            _ => {
                added.insert(comment);
            }
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::with_path;

    #[test]
    fn only_whole_paths_get_another_name() {
        let message = "a.py: also in src/a.py, a.pyi, a.py.in, x-a.py, a.py.";
        let expected = "b.py: also in src/a.py, a.pyi, a.py.in, x-a.py, b.py.";
        assert_eq!(with_path(message, "a.py", "b.py"), expected);
    }
}
