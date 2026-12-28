//! What to do about a finding, where that does not depend on the design of the code.
//!
//! A rule can tell that a function is too long, but not whether to split it, so a finding
//! about the structure of the code names no fix. An agent would follow it.

use crate::report::{Change, CheckReport, Finding};

const REMEDIES: &[(&str, &str)] = &[
    (
        "weakened_tests",
        "Check whether the behavior was meant to change. If it was, leave the test as it is and say so to the reviewer. If not, let the test check what it checked before, and fix the code.",
    ),
    (
        "missed_edits",
        "Read this file and decide whether this change needs an edit there. If it does not, leave the file as it is.",
    ),
];

/// Write into the findings what to do about them, unless their rule did. A person has
/// accepted the allowed ones.
pub(crate) fn add_remedies(report: &mut CheckReport) {
    let findings = report.findings.iter_mut();
    for finding in findings.filter(|it| it.remediation.is_none()) {
        finding.remediation = remedy(finding);
    }
}

/// How to undo what hides the finding, and what its rule says.
fn remedy(finding: &Finding) -> Option<String> {
    let undo = match finding.change {
        Some(Change::Ignored) => Some("Remove the new ignore comment."),
        Some(Change::Loosened) => {
            Some("Take back what this change does to the config or the baseline.")
        }
        _ => None,
    };
    let known = REMEDIES.iter().find(|(id, _)| *id == finding.rule_id);
    let parts: Vec<&str> = undo
        .into_iter()
        .chain(known.map(|(_, text)| *text))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}
