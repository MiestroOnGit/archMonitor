use crate::ids::TypeId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Type that implements or extends a contract.
///
/// The implementor may be another contract, which passes its own implementors on.
/// It may also be missing from the type facts, as `u8` or an object literal is.
/// Such an implementor counts as concrete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplementationFact {
    pub implementor: TypeId,
    pub contract: TypeId,
    pub file: PathBuf,
    pub line: u32,
}

/// A supertype that another language of the project may declare, such as a Java
/// interface of a Kotlin class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupertypeFact {
    pub implementor: TypeId,
    /// The qualified names that the supertype can stand for. The first one that
    /// the project declares is meant.
    pub names: Vec<String>,
    pub file: PathBuf,
    pub line: u32,
}

/// A reference in the body, signature or base list of one declared type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeUseFact {
    pub owner: TypeId,
    pub target: TypeTarget,
    pub file: PathBuf,
    pub line: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub type_only: bool,
}

/// JVM names can refer to a declaration in the other frontend. Resolve those
/// after merging, keeping equally ranked wildcard candidates together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypeTarget {
    Resolved(TypeId),
    Ambiguous,
    Jvm {
        names: Vec<String>,
        stars: Vec<String>,
        #[serde(skip)]
        site: Option<crate::Site>,
    },
}
