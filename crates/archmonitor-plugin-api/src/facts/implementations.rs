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
