use crate::ids::{LanguageId, PackageId, TypeId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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

/// Named architecture unit.
///
/// Java packages come from `package` declarations. TypeScript, JavaScript, Python,
/// C, and C++ packages are directories. Rust packages are modules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFact {
    pub id: PackageId,
    pub name: String,
    pub language: LanguageId,
    /// Path relative to the project root, using `/` separators.
    pub path: PathBuf,
    pub parent: Option<PackageId>,
    pub files: Vec<PathBuf>,
}

/// Named class, interface, trait, struct, enum, or abstract type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeFact {
    pub id: TypeId,
    pub name: String,
    pub qualified_name: String,
    pub package_id: PackageId,
    pub file: PathBuf,
    pub line: u32,
    pub kind: TypeKind,
    pub parent_type: Option<TypeId>,
    /// True for interfaces, traits, abstract classes, Python ABC/Protocol.
    pub is_contract: bool,
    /// True when the type can be instantiated as an implementation.
    pub is_concrete: bool,
    pub is_nested: bool,
    pub nested_in_function: bool,
    pub is_static_nested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    Class,
    Interface,
    Trait,
    Struct,
    Enum,
    AbstractClass,
    Union,
}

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

/// Concrete type that implements or extends a contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplementationFact {
    pub implementor: TypeId,
    pub contract: TypeId,
    pub file: PathBuf,
    pub line: u32,
}

/// Constructor, initializer, or annotated field injection site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectionFact {
    pub type_id: TypeId,
    pub site: InjectionSite,
    pub collaborator_count: u32,
    pub collaborators: Vec<String>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InjectionSite {
    Constructor,
    Initializer,
    Field,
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

/// Parse recovery note. Recovered facts may still be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseDiagnostic {
    pub file: PathBuf,
    pub line: Option<u32>,
    pub message: String,
}

/// Function or method with language-neutral size and complexity metrics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionFact {
    pub name: String,
    pub file: PathBuf,
    pub line: u32,
    pub line_count: u32,
    pub nesting_depth: u32,
    pub cyclomatic_complexity: u32,
}
