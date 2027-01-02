use super::unique_keys;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Error as DeError, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    #[default]
    Warn,
    Off,
}

/// Hand-written because a derived enum also reads tables such as `{error = {}}`,
/// and each format words that error in its own way.
impl<'de> Deserialize<'de> for Severity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(SeverityVisitor)
    }
}

struct SeverityVisitor;

impl Visitor<'_> for SeverityVisitor {
    type Value = Severity;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("`error`, `warn`, or `off`")
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Severity, E> {
        match value {
            "error" => Ok(Severity::Error),
            "warn" => Ok(Severity::Warn),
            "off" => Ok(Severity::Off),
            _ => Err(E::unknown_variant(value, &["error", "warn", "off"])),
        }
    }
}

/// A rule entry may be a bare bool/number or a table with severity and params.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RuleValue {
    Bool(bool),
    Number(u64),
    Table(Box<RuleTable>),
}

impl RuleValue {
    /// Whether an entry turns its rule on. `false`, `enabled: false`, and a
    /// `severity: off` of the rule itself turn it off. Then only another entry of
    /// that rule turns it on again, and no severity of an override or a nested config.
    pub(crate) fn turns_on(&self) -> bool {
        match self {
            Self::Bool(enabled) => *enabled,
            Self::Number(_) => true,
            Self::Table(table) => {
                table.enabled != Some(false) && table.severity != Some(Severity::Off)
            }
        }
    }
}

impl<'de> Deserialize<'de> for RuleValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(RuleValueVisitor)
    }
}

/// Hand-written so a misspelled field is reported by name. A derived untagged
/// enum only says that no variant matched.
pub(super) struct RuleValueVisitor;

impl<'de> Visitor<'de> for RuleValueVisitor {
    type Value = RuleValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a boolean, a non-negative integer, or a table of rule settings")
    }

    fn visit_bool<E: DeError>(self, value: bool) -> Result<RuleValue, E> {
        Ok(RuleValue::Bool(value))
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<RuleValue, E> {
        Ok(RuleValue::Number(value))
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<RuleValue, E> {
        u64::try_from(value)
            .map(RuleValue::Number)
            .map_err(|_| E::custom(format!("rule limit {value} must not be negative")))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RuleValue, A::Error> {
        let table = RuleTable::deserialize(MapAccessDeserializer::new(map))?;
        Ok(RuleValue::Table(Box::new(table)))
    }
}

/// An empty list replaces an inherited one. A list that is not set keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleTable {
    #[serde(default)]
    pub only: Option<String>,
    #[serde(default)]
    pub shared: Option<Vec<String>>,
    #[serde(default)]
    pub parents: Option<Vec<String>>,
    #[serde(default)]
    pub indirect: Option<bool>,
    #[serde(default)]
    pub exhaustive: Option<bool>,
    #[serde(default)]
    pub project_prefixes: Option<Vec<String>>,
    #[serde(default)]
    pub targets: Option<Vec<ProtectedTarget>>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub severity: Option<Severity>,
    #[serde(default)]
    pub exclude: Option<Vec<String>>,
    #[serde(default)]
    pub min: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
    #[serde(default)]
    pub allow_static_nested: Option<bool>,
    #[serde(default)]
    pub allow_parent: Option<bool>,
    #[serde(default)]
    pub allow_within: Option<bool>,
    #[serde(default)]
    pub rust_crate_items: Option<bool>,
    #[serde(default)]
    pub skip_comments: Option<bool>,
    #[serde(default)]
    pub skip_tests: Option<bool>,
    #[serde(default)]
    pub skip_type_imports: Option<bool>,
    #[serde(default)]
    pub test_paths: Option<Vec<String>>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    #[serde(default, deserialize_with = "unique_keys::deserialize_option")]
    pub may_depend_on: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub forbidden: Option<Vec<ForbiddenDependency>>,
    #[serde(default)]
    pub min_tokens: Option<u64>,
    #[serde(default)]
    pub ignore_names: Option<bool>,
    #[serde(default)]
    pub entry_points: Option<Vec<String>>,
    #[serde(default)]
    pub test_only: Option<bool>,
    #[serde(default)]
    pub entry_files: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForbiddenDependency {
    pub from: String,
    /// A package of the project.
    #[serde(default)]
    pub to: Option<String>,
    /// A library outside the project.
    #[serde(default)]
    pub external: Option<String>,
    /// Whether paths through other packages of the project count too.
    #[serde(default)]
    pub indirect: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncapsulationConfig {
    #[serde(default)]
    pub internal_names: Option<Vec<String>>,
    #[serde(default, deserialize_with = "unique_keys::deserialize")]
    pub public_entries: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub modules: Option<Vec<PublicApi>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicApi {
    pub root: String,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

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
