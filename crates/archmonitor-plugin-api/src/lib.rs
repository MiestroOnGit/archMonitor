//! Language-neutral frontend contract for archMonitor.
//!
//! Frontends extract and resolve language facts. Core never sees a language AST.
//! External plugins speak the same [`LanguageFacts`] JSON protocol.

mod build;
pub use build::{manifest_path, BuildModule, BuildReference, BuildRegion, Condition};
mod context;
mod facts;
mod frontend;
mod ids;
mod jsonc;
mod links;
pub use links::{Candidates, LinkQuestion, LinkRequest, LinkUse};
mod protocol;

pub use context::{physical_line_count, slash_path, ExtractContext, FileMetrics, SourceFile};
pub use facts::{
    AssertionFact, EdgeFact, FactSites, FunctionDeclaration, FunctionFact, GoFact, GoSite,
    ImplementationFact, InjectionFact, InjectionSite, LanguageFacts, NameUse, PackageFact,
    ParseDiagnostic, Strength, SupertypeFact, TestFact, TypeFact, TypeKind, UnresolvedDependency,
    AssertionFact, EdgeFact, FactSites, FunctionDeclaration, FunctionFact, ImplementationFact,
    InjectionFact, InjectionSite, LanguageFacts, NameUse, PackageFact, ParseDiagnostic, Strength,
    SupertypeFact, TestFact, TypeFact, TypeKind, TypeTarget, TypeUseFact, UnresolvedDependency,
    UsageFacts, UseTarget,
    InjectionFact, InjectionSite, ItemUse, LanguageFacts, NameUse, PackageFact, ParseDiagnostic,
    Strength, SupertypeFact, TestFact, TypeFact, TypeKind, UnresolvedDependency, UsageFacts,
    UseTarget,
    npm_package_name, AssertionFact, EdgeFact, FactSites, FunctionDeclaration, FunctionFact,
    ImplementationFact, ImportAccess, InjectionFact, InjectionSite, LanguageFacts, NameUse,
    NpmManifest, PackageFact, ParseDiagnostic, PrivatePythonImport, Strength, SupertypeFact,
    TestFact, TypeFact, TypeKind, UnresolvedDependency, UsageFacts, UseTarget,
};
pub use frontend::{
    FrontendError, LanguageFrontend, Site, SourceComment, SourceLinks, SourceToken, TokenKind,
};
pub use ids::{LanguageId, PackageId, TypeId};
pub use jsonc::read_jsonc;
pub use protocol::{PluginRequest, PluginResponse, PROTOCOL_VERSION};

/// Crate-level result type used by frontends.
pub type Result<T> = std::result::Result<T, FrontendError>;
