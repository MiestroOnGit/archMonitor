use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectedTarget {
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub external: Option<String>,
    pub allow: Vec<String>,
    #[serde(default)]
    pub include_children: bool,
}
