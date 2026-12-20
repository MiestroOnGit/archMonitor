use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Parse recovery note. Recovered facts may still be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseDiagnostic {
    pub file: PathBuf,
    pub line: Option<u32>,
    pub message: String,
}
