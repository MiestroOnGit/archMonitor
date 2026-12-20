use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
