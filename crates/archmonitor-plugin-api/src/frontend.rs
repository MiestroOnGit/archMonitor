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

    /// The comments of a file, which may hold `archmonitor:ignore`.
    ///
    /// `None` means that the frontend cannot tell comments from strings. The core
    /// then looks for common comment markers in the text.
    fn comments(&self, _file: &SourceFile) -> Option<Vec<SourceComment>> {
        None
    }
}

/// One comment, with its markers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceComment {
    pub text: String,
    /// First line, counted from 1.
    pub line: u32,
    /// Whether code shares a line with the comment.
    pub beside_code: bool,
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
