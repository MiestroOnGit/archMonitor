use crate::context::{ExtractContext, FileMetrics, SourceFile};
use crate::facts::{LanguageFacts, UsageFacts};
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

    /// The tokens of a file without its comments and imports, in source order.
    /// `no_duplicate_code` compares them.
    ///
    /// `None` means that the frontend has no tokens. The rule then skips the file.
    fn tokens(&self, _file: &SourceFile) -> Option<Vec<SourceToken>> {
        None
    }

    /// The functions of this language, and every name that may stand for one.
    /// `no_unused_code` compares them. `files` holds the files of all languages, and the
    /// result names files by their index in it.
    ///
    /// `None` means that the frontend cannot tell. The rule then checks no function of the
    /// language, and takes each word of its files for a use.
    fn usage(&self, _files: &[SourceFile]) -> Option<UsageFacts> {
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

/// One word, literal, or sign of the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceToken {
    pub text: String,
    /// First line, counted from 1.
    pub line: u32,
    pub kind: TokenKind,
    /// Whether only a test build compiles it, although its file also holds production
    /// code, as with `#[cfg(test)]` in Rust.
    pub in_test: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Name,
    /// The text of a string, or a number.
    Literal,
    Other,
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
