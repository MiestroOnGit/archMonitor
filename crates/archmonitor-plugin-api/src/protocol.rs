use crate::context::{ExtractContext, SourceFile};
use crate::facts::LanguageFacts;
use serde::{Deserialize, Serialize};

/// JSON protocol version spoken by `archmonitor-plugin-<lang>` executables.
pub const PROTOCOL_VERSION: u32 = 1;

/// Request written to an external plugin on stdin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginRequest {
    pub protocol_version: u32,
    pub context: ExtractContext,
    pub files: Vec<SourceFile>,
}

/// Response read from an external plugin on stdout.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginResponse {
    pub protocol_version: u32,
    pub facts: LanguageFacts,
}

impl PluginRequest {
    pub fn new(context: ExtractContext, files: Vec<SourceFile>) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            context,
            files,
        }
    }
}

impl PluginResponse {
    pub fn new(facts: LanguageFacts) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            facts,
        }
    }
}
