use crate::ids::{PackageId, TypeId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    /// True for interfaces, traits, abstract classes, Python ABC/Protocol, when the
    /// project is expected to implement them. An annotation type is not a contract.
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

/// Kotlin classes and top-level declarations, including public overloads that
/// make an import ambiguous.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityFact {
    pub qualified_name: String,
    pub file: PathBuf,
    pub line: u32,
    pub internal: bool,
}
