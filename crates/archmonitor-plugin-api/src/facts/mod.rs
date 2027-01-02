//! Language-neutral facts emitted by frontends.

mod dependencies;
mod diagnostics;
mod functions;
mod go;
pub use go::{GoFact, GoSite};
mod implementations;
mod injections;
mod npm;
mod packages;
mod sites;
mod tests;
mod types;
mod usage;

pub use dependencies::{EdgeFact, ImportAccess, PrivatePythonImport, UnresolvedDependency};
pub use diagnostics::ParseDiagnostic;
pub use functions::FunctionFact;
pub use implementations::{ImplementationFact, SupertypeFact, TypeTarget, TypeUseFact};
pub use injections::{InjectionFact, InjectionSite};
pub use npm::{npm_package_name, NpmManifest};
pub use packages::PackageFact;
pub use sites::{FactSites, ItemUse};
pub use packages::{NamespaceFact, PackageFact};
pub use sites::FactSites;
pub use tests::{AssertionFact, Strength, TestFact};
pub use types::{TypeFact, TypeKind, VisibilityFact};
pub use usage::{FunctionDeclaration, NameUse, UsageFacts, UseTarget};

use crate::ids::{LanguageId, PackageId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Facts emitted by one language frontend after extraction and resolution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageFacts {
    #[serde(skip)]
    pub sites: FactSites,
    pub language: LanguageId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub go: Vec<GoFact>,
    pub packages: Vec<PackageFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub namespaces: Vec<NamespaceFact>,
    pub types: Vec<TypeFact>,
    pub edges: Vec<EdgeFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_access: Vec<ImportAccess>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub private_python_imports: Vec<PrivatePythonImport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub npm_packages: BTreeMap<PathBuf, NpmManifest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub type_only_external: Vec<(PathBuf, u32, String)>,
    pub implementations: Vec<ImplementationFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub type_uses: Vec<TypeUseFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visibility: Vec<VisibilityFact>,
    pub injections: Vec<InjectionFact>,
    /// Qualified names in code that could name a library. Keep these separate
    /// from unresolved imports, since some can also be member expressions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qualified: Vec<UnresolvedDependency>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub diagnostics: Vec<ParseDiagnostic>,
    /// Function and method metrics. Older plugins may omit this field.
    #[serde(default)]
    pub functions: Vec<FunctionFact>,
    /// The path that code imports a package by, where a language has rules about
    /// it. Only Go does.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub import_paths: BTreeMap<PackageId, String>,
    /// Whether the files of a package use each other without an import, as in Java and
    /// Go. A path of dependencies then goes on from any file of a package.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_packages: bool,
    /// Supertypes that a related language may declare. Only Java and Kotlin report
    /// them, in a project that holds both.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supertypes: Vec<SupertypeFact>,
    /// Files that only a test build compiles, where other files say so. Only Rust
    /// reports them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_files: Vec<PathBuf>,
    /// The functions of test code. `None` when the frontend does not report them, so
    /// that this is not taken for a project without tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<Vec<TestFact>>,
}

impl LanguageFacts {
    pub fn new(language: LanguageId) -> Self {
        Self {
            language,
            ..Self::default()
        }
    }
}
