use serde::{Deserialize, Serialize};

/// Indexes that a build writes, which say what each name in the code stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScipConfig {
    /// Files in the SCIP format, relative to the project root. One that is missing is no
    /// error, because only a build has it.
    #[serde(default)]
    pub indexes: Vec<String>,
}
