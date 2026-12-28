//! What to do about a finding, where that does not depend on the design of the code.
//!
//! A rule can tell that a function is too long, but not whether to split it, so a finding
//! about the structure of the code names no fix. An agent would follow it.

use crate::report::{Change, CheckReport, Finding};

/// Write into each finding that the change hides how to undo that. A person has accepted
/// the allowed ones.
pub(crate) fn add_remedies(report: &mut CheckReport) {
    for finding in &mut report.findings {
        finding.remediation = remedy(finding).map(Into::into);
    }
}

fn remedy(finding: &Finding) -> Option<&'static str> {
    match finding.change? {
        Change::Ignored => Some("Remove the new ignore comment."),
        Change::Loosened => Some("Take back what this change does to the config or the baseline."),
        Change::New | Change::Worse => None,
    }
}
