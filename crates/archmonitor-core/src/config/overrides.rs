use super::rule::{EncapsulationConfig, RuleValue, RuleValueVisitor, Severity};
use super::unique_keys;
use serde::de::value::StrDeserializer;
use serde::de::{Error as DeError, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OverrideConfig {
    pub languages: Vec<String>,
    pub paths: Vec<String>,
    pub rules: BTreeMap<String, RuleValue>,
    pub severity: Option<Severity>,
    pub encapsulation: Option<EncapsulationConfig>,
    /// Files that `paths` covers only since a change moved them there.
    #[serde(skip)]
    pub(crate) except: BTreeSet<PathBuf>,
}

/// Accept `severity` either beside `rules` or nested inside the `rules` map, matching
/// the documented override examples.
impl<'de> Deserialize<'de> for OverrideConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let helper = OverrideHelper::deserialize(deserializer)?;
        let (rules, nested_severity) = split_override_rules(helper.rules)?;
        Ok(Self {
            languages: helper.languages,
            paths: helper.paths,
            rules,
            severity: helper.severity.or(nested_severity),
            encapsulation: helper.encapsulation,
            except: BTreeSet::new(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverrideHelper {
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default, deserialize_with = "unique_keys::deserialize")]
    rules: BTreeMap<String, RuleMapValue>,
    #[serde(default)]
    severity: Option<Severity>,
    #[serde(default)]
    encapsulation: Option<EncapsulationConfig>,
}

enum RuleMapValue {
    Rule(RuleValue),
    Severity(Severity),
}

impl<'de> Deserialize<'de> for RuleMapValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(RuleMapValueVisitor)
    }
}

struct RuleMapValueVisitor;

impl<'de> Visitor<'de> for RuleMapValueVisitor {
    type Value = RuleMapValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        RuleValueVisitor.expecting(f)
    }

    fn visit_bool<E: DeError>(self, value: bool) -> Result<RuleMapValue, E> {
        RuleValueVisitor.visit_bool(value).map(RuleMapValue::Rule)
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<RuleMapValue, E> {
        RuleValueVisitor.visit_u64(value).map(RuleMapValue::Rule)
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<RuleMapValue, E> {
        RuleValueVisitor.visit_i64(value).map(RuleMapValue::Rule)
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<RuleMapValue, E> {
        Severity::deserialize(StrDeserializer::new(value)).map(RuleMapValue::Severity)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RuleMapValue, A::Error> {
        RuleValueVisitor.visit_map(map).map(RuleMapValue::Rule)
    }
}

fn split_override_rules<E: serde::de::Error>(
    entries: BTreeMap<String, RuleMapValue>,
) -> Result<(BTreeMap<String, RuleValue>, Option<Severity>), E> {
    let mut rules = BTreeMap::new();
    let mut severity = None;
    for (key, value) in entries {
        apply_override_entry(key, value, &mut rules, &mut severity)?;
    }
    Ok((rules, severity))
}

fn apply_override_entry<E: serde::de::Error>(
    key: String,
    value: RuleMapValue,
    rules: &mut BTreeMap<String, RuleValue>,
    severity: &mut Option<Severity>,
) -> Result<(), E> {
    match value {
        RuleMapValue::Rule(rule) => {
            rules.insert(key, rule);
            Ok(())
        }
        RuleMapValue::Severity(found) => apply_nested_severity(&key, found, severity),
    }
}

fn apply_nested_severity<E: serde::de::Error>(
    key: &str,
    found: Severity,
    severity: &mut Option<Severity>,
) -> Result<(), E> {
    if key != "severity" {
        return Err(E::custom(format!(
            "rule '{key}' cannot be a severity string"
        )));
    }
    if severity.is_none() {
        *severity = Some(found);
    }
    Ok(())
}
