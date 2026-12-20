use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    #[default]
    Warn,
    Off,
}

/// A rule entry may be a bare bool/number or a table with severity and params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuleValue {
    Bool(bool),
    Number(u64),
    Table(RuleTable),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleTable {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub severity: Option<Severity>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub min: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
    #[serde(default)]
    pub allow_static_nested: Option<bool>,
    #[serde(default)]
    pub skip_comments: Option<bool>,
    #[serde(default)]
    pub layers: Vec<String>,
    #[serde(default)]
    pub may_depend_on: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub forbidden: Vec<ForbiddenDependency>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForbiddenDependency {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EncapsulationConfig {
    #[serde(default)]
    pub internal_names: Option<Vec<String>>,
    #[serde(default)]
    pub public_entries: BTreeMap<String, Vec<String>>,
}
