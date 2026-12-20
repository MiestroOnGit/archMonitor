use crate::ids::PackageId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Resolved dependency from one package or file to another project unit.
///
/// Unresolved targets must not appear here. External libraries stay external.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeFact {
    pub from_package: PackageId,
    pub from_file: PathBuf,
    pub to_package: PackageId,
    pub to_file: Option<PathBuf>,
    pub line: u32,
    pub raw_target: String,
}

/// Import, include, or `use` that could not be resolved to a project unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnresolvedDependency {
    pub from_package: Option<PackageId>,
    pub from_file: PathBuf,
    pub line: u32,
    pub target: String,
    /// True when the target is an external library rather than a missing project unit.
    pub external: bool,
}
