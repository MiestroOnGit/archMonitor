use crate::context::{ExtractContext, FileMetrics, SourceFile};
use crate::facts::LanguageFacts;
use crate::ids::LanguageId;
use thiserror::Error;

/// Language strategy. Core iterates frontends and never switches on syntax.
pub trait LanguageFrontend: Send + Sync {
    fn id(&self) -> LanguageId;
    fn file_extensions(&self) -> &[&str];
    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError>;

    /// Line counts used by `max_lines_per_file`.
    ///
    /// The default counts every physical line. Frontends that can see comments
    /// should also fill `code_line_count`.
    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        FileMetrics::physical(&file.contents)
    }
}

#[derive(Debug, Error)]
pub enum FrontendError {
    #[error("{0}")]
    Message(String),
    #[error("failed to parse {path}: {message}")]
    Parse { path: String, message: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl FrontendError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}
