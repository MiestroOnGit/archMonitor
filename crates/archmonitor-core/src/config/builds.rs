use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) const BUILD_RULES: &[&str] = &[
    "no_package_cycles",
    "max_package_fan_out",
    "package_dependency_direction",
    "forbidden_dependencies",
];

impl super::LoadedConfig {
    pub(crate) fn for_manifests(&self) -> Self {
        let mut config = self.clone();
        config.raw.rules = std::mem::take(&mut config.raw.build_rules);
        config.raw.overrides.clear();
        config.nested.clear();
        config
    }
}

/// Each named build sets its own targets and flags. Omitted flags are off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildConfiguration {
    pub configuration: Option<String>,
    pub platform: Option<String>,
    pub target_framework: Option<String>,
    pub goos: Option<String>,
    pub goarch: Option<String>,
    pub tags: Vec<String>,
    pub target_os: Option<String>,
    pub target_arch: Option<String>,
    pub target_env: Option<String>,
    pub target_family: Option<String>,
    pub features: Vec<String>,
    pub symbols: Vec<String>,
}

impl BuildConfiguration {
    pub(crate) fn validate(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("build_configurations needs a nonempty build name".into());
        }
        let targets = [
            &self.configuration,
            &self.platform,
            &self.target_framework,
            &self.goos,
            &self.goarch,
            &self.target_os,
            &self.target_arch,
            &self.target_family,
        ];
        let flags = self.tags.iter().chain(&self.symbols).chain(&self.features);
        if targets
            .into_iter()
            .flatten()
            .chain(flags)
            .any(|value| value.trim().is_empty())
        {
            return Err(format!(
                "build_configurations.{name} has an empty target or flag"
            ));
        }
        Ok(())
    }
}

pub(super) fn schema() -> Value {
    let target = json!({"type":["string","null"],"minLength":1});
    let flags = json!({"type":["array","null"],"items":{"type":"string","minLength":1}});
    json!({"type":["object","null"],"propertyNames":{"minLength":1},
    "additionalProperties":{"type":["object","null"],"additionalProperties":false,
    "properties":{"configuration":target,"platform":target,"target_framework":target,"goos":target, "goarch": target,"tags":flags,
      "target_os":target,"target_arch":target,"target_env":{"type":["string","null"]},
      "target_family":target,"features":flags,"symbols":flags}}})
}
