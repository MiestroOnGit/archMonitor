use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Function or method with language-neutral size and complexity metrics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionFact {
    pub name: String,
    /// The names of the types and functions around it, such as `Shop.Cart`. It tells
    /// functions of the same name apart. A plugin may leave it out.
    #[serde(default)]
    pub scope: Option<String>,
    pub file: PathBuf,
    pub line: u32,
    pub line_count: u32,
    pub nesting_depth: u32,
    pub cyclomatic_complexity: u32,
    /// Original declaration token and parameter signature for test comparisons.
    #[serde(skip)]
    pub declaration: Option<(std::ops::Range<usize>, String)>,
    /// An indexed test may call a helper whose last assertion was removed.
    #[serde(skip)]
    pub empty_body: bool,
}
