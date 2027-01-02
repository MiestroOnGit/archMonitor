//! archMonitor core: discovery, config, policy, graph, rules, and reports.
//!
//! This crate depends on `archmonitor-plugin-api` only. Language frontends are
//! injected by the CLI.

mod baseline;
mod config;
mod coverage;
mod discovery;
mod encapsulation;
mod facade;
mod graph;
mod history;
mod init;
mod init_config;
mod init_hooks;
mod policy;
mod policy_paths;
mod report;
mod rules;
mod scip;
mod scope;
mod suppressions;

pub use crate::config::BUILTIN_RULE_IDS;
pub use baseline::{Baseline, BaselineError};
pub use config::{
    config_schema, find_project_root, load_config, BaselineConfig, BuildConfiguration,
    ChangeCheckConfig, ConfigError, ConfigFormat, EncapsulationConfig, Growth, LoadedConfig,
    NestedConfig, OverrideConfig, RawConfig, Response, RuleTable, RuleValue, ScipConfig, ScipMode,
    ScipNeeds, Severity, CONFIG_FILES, SCHEMA_URL,
};
pub use discovery::{discover_files, DiscoveryResult, Excluded};
pub use encapsulation::{classify_visibility, ResolvedEncapsulation, Visibility};
pub use facade::{
    Answer, Base, CheckFacade, CheckOptions, FacadeError, Question, Target, UnitName,
};
pub use graph::{
    attach_file_metrics, merge_graph, ArchGraph, FunctionNames, GraphFile, GraphFunction,
    GraphPackage, GraphType, ResolvedEdge,
};
pub use history::{FileEdit, History, Past};
pub use init::{detect_languages, init_project, InitError, InitOptions, InitResult};
pub use policy::{resolve_policy, PolicyIndex, ResolvedPolicy, ResolvedRule, RuleParams};
pub use report::{
    render_report, Change, CheckReport, Finding, OutputFormat, RelatedLocation, TextDetail,
};
pub use rules::{builtin_rules, rule_summary, Rule, RuleEngine};
pub use scip::{is_dotnet_build, scip_build_inputs, ComparisonIndexes, ScipCoverage, ScipError};
pub use scope::Scoped;

pub use archmonitor_plugin_api::{LanguageFrontend, LanguageId};
