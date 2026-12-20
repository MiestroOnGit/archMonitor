use crate::ids::TypeId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Concrete type that implements or extends a contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplementationFact {
    pub implementor: TypeId,
    pub contract: TypeId,
    pub file: PathBuf,
    pub line: u32,
}
