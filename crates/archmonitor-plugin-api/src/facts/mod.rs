//! Language-neutral facts emitted by frontends.

mod dependencies;
mod diagnostics;
mod functions;
mod implementations;
mod injections;
mod packages;
mod types;

pub use dependencies::{EdgeFact, UnresolvedDependency};
pub use diagnostics::ParseDiagnostic;
pub use functions::FunctionFact;
pub use implementations::ImplementationFact;
pub use injections::{InjectionFact, InjectionSite};
pub use packages::PackageFact;
pub use types::{TypeFact, TypeKind};

use crate::ids::LanguageId;
use serde::{Deserialize, Serialize};

/// Facts emitted by one language frontend after extraction and resolution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageFacts {
    pub language: LanguageId,
    pub packages: Vec<PackageFact>,
    pub types: Vec<TypeFact>,
    pub edges: Vec<EdgeFact>,
    pub implementations: Vec<ImplementationFact>,
    pub injections: Vec<InjectionFact>,
    pub unresolved: Vec<UnresolvedDependency>,
    pub diagnostics: Vec<ParseDiagnostic>,
    /// Function and method metrics. Older plugins may omit this field.
    #[serde(default)]
    pub functions: Vec<FunctionFact>,
}

impl LanguageFacts {
    pub fn new(language: LanguageId) -> Self {
        Self {
            language,
            ..Self::default()
        }
    }
}
