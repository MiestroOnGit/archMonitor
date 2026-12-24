//! Match the findings and comments of two checks.

use super::Comparison;
use crate::baseline::Baseline;
use crate::config::{load_config, ConfigError, Growth};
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
            let message = &finding.message;
            finding.message = message.replace(&slash_path(file), &slash_path(new));
            file.clone_from(new);
        }
    }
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

/// The findings that only a comment of the change accepts. Those of the old rules
/// come first, because the new ones may not have them.
pub(super) fn hidden_by_comments(old: Option<&Comparison>, new: &Comparison) -> Vec<Finding> {
    let mut hidden: Vec<Finding> = Vec::new();
    for comparison in old.into_iter().chain([new]) {
        let added = added_comments(&comparison.before, &comparison.after);
        for (finding, comment) in &comparison.after.accepted {
            let is_listed = hidden.iter().any(|other| is_same_finding(finding, other));
            if added.contains(comment) && !is_listed {
                hidden.push(finding.clone());
            }
        }
    }
    let hidden = hidden.into_iter();
    hidden
        .map(|finding| finding.hidden_by(Change::Ignored, "a new comment accepts it"))
        .collect()
}

/// The comments that the old code does not have. Of several with the same text in
/// one file, those that accept what one accepted before are the old ones.
fn added_comments<'a>(before: &Checked, after: &'a Checked) -> BTreeSet<&'a Comment> {
    let findings = |checked: &Checked| -> Vec<Finding> {
        let accepted = checked.accepted.iter();
        accepted.map(|(finding, _)| finding.clone()).collect()
    };
    let known = Baseline::from_findings(&findings(before)).accepted(&findings(after), Growth::Any);
    let accepted = after.accepted.iter().zip(known);
    let in_use: BTreeSet<&Comment> = accepted
        .filter(|(_, is_known)| *is_known)
        .map(|((_, comment), _)| comment)
        .collect();

    let mut left: BTreeMap<_, usize> = BTreeMap::new();
    for comment in &before.comments {
        *left.entry((&comment.file, &comment.text)).or_default() += 1;
    }
    let mut comments: Vec<&Comment> = after.comments.iter().collect();
    comments.sort_by_key(|comment| !in_use.contains(comment));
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
