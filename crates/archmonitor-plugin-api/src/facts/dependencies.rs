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
    /// True when only a test build compiles the import, although its file also
    /// holds production code, as with `#[cfg(test)]` in Rust. Core knows test
    /// files by their paths, so a frontend does not report those.
    #[serde(default)]
    pub in_test: bool,
    /// True when the import only serves type checks and is gone at run time, as
    /// with `import type` in TypeScript.
    #[serde(default)]
    pub type_only: bool,
}

/// Whether an import goes through an explicitly declared package entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportAccess {
    pub from_file: PathBuf,
    pub line: u32,
    pub target: String,
    pub public: bool,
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
    /// See [`EdgeFact::in_test`].
    #[serde(default)]
    pub in_test: bool,
}

/// A name omitted from a Python module's static public surface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivatePythonImport {
    pub from_file: PathBuf,
    pub line: u32,
    pub to_file: PathBuf,
    pub name: String,
    pub declaration: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::{EdgeFact, UnresolvedDependency};

    #[test]
    fn plugins_may_leave_out_the_marks() {
        let edge = r#"{"from_package":"demo:a","from_file":"a.demo","to_package":"demo:b","to_file":null,"line":1,"raw_target":"b"}"#;
        let edge: EdgeFact = serde_json::from_str(edge).unwrap();
        assert!(!edge.in_test && !edge.type_only);
        let library = r#"{"from_package":"demo:a","from_file":"a.demo","line":1,"target":"b","external":true}"#;
        let library: UnresolvedDependency = serde_json::from_str(library).unwrap();
        assert!(!library.in_test);
    }
}
