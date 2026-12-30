use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScipMode {
    Off,
    #[default]
    Auto,
    Required,
}

/// Indexes that a build writes, which say what each name in the code stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScipConfig {
    #[serde(default)]
    pub mode: ScipMode,
    /// Files in the SCIP format, relative to the project root. One that is missing is no
    /// error, because only a build has it.
    #[serde(default)]
    pub indexes: Vec<String>,
}
