use serde::{Deserialize, Serialize};

/// What `check --base` does when a change gets around the rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeCheckConfig {
    /// For a finding that the config or the baseline of the change accepts.
    #[serde(default)]
    pub loosened_rules: Option<Response>,
    /// For a finding that a new `archmonitor:ignore` comment accepts.
    #[serde(default)]
    pub ignore_comments: Option<Response>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Response {
    /// Count it like any other finding.
    #[default]
    Fail,
    /// List it, and leave the exit code alone.
    Report,
}
