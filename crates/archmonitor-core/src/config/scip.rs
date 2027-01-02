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
    /// SCIP files relative to the project root. Missing files are errors in required mode.
    #[serde(default)]
    pub indexes: Vec<String>,
}

/// Work requested by rules in any part of the project, after discovery.
#[derive(Clone, Copy, Debug)]
pub struct ScipNeeds {
    pub graph: bool,
    pub usage: bool,
    pub tests: bool,
    pub required: bool,
}

pub(crate) const IMPORT_RULES: &[&str] = &[
    "no_file_cycles",
    "max_package_fan_in",
    "no_unresolved_project_imports",
    "independent_packages",
    "no_private_header_leaks",
    "no_package_cycles",
    "protected_dependencies",
    "forbidden_dependencies",
    "max_package_fan_out",
    "package_dependency_direction",
    "no_internal_imports",
    "no_production_depends_on_test",
    "no_undeclared_dependencies",
    "no_relative_package_imports",
    "no_private_python_imports",
    "no_unreachable_files",
];

impl super::LoadedConfig {
    pub fn scip_needs(&self) -> ScipNeeds {
        let graph = [
            "no_base_uses_derived",
            "no_type_cycles",
            "min_interface_implementations",
            "max_injected_dependencies",
        ];
        ScipNeeds {
            graph: graph
                .iter()
                .chain(IMPORT_RULES)
                .any(|rule| self.turns_on(rule)),
            tests: self.turns_on("weakened_tests"),
            usage: self.turns_on("no_unused_code"),
            required: self
                .raw
                .scip
                .as_ref()
                .is_some_and(|s| s.mode == ScipMode::Required),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{load_config, ScipMode};

    #[test]
    fn graph_rules_and_coverage_can_each_request_indexes_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archmonitor.yaml");
        std::fs::write(&path, "version: 1\nrules: {no_package_cycles: true}\n").unwrap();
        let mut config = load_config(dir.path(), None).unwrap();
        let needs = config.scip_needs();
        assert!(needs.graph && !needs.usage && !needs.required);
        config.raw.rules.clear();
        config.raw.scip = Some(super::ScipConfig {
            mode: ScipMode::Required,
            ..Default::default()
        });
        let needs = config.scip_needs();
        assert!(!needs.graph && !needs.usage && needs.required);
    }
}
