use crate::ids::{LanguageId, PackageId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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

/// A namespace at its declaration, before partial types and packages merge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamespaceFact {
    pub name: String,
    pub file: PathBuf,
    pub line: u32,
}
