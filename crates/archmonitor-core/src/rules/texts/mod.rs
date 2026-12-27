//! What the built-in rules say about themselves and about their findings.

mod remedies;
mod summaries;

pub(crate) use remedies::add_remedies;
pub use summaries::rule_summary;
