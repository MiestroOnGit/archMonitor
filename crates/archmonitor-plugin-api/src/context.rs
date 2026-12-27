use crate::ids::LanguageId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One discovered source file assigned to a language frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    /// Absolute path on disk.
    pub path: PathBuf,
    /// Path relative to the project root, using `/` separators.
    pub relative_path: PathBuf,
    pub language: LanguageId,
    pub contents: String,
}

/// Language-neutral extraction context. It does not contain rule config.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractContext {
    pub project_root: PathBuf,
    pub roots: Vec<PathBuf>,
    pub files: Vec<SourceFile>,
    /// Whether anything reads [`LanguageFacts::tests`](crate::LanguageFacts::tests). To
    /// collect them takes time, so a frontend may leave them out otherwise.
    #[serde(default)]
    pub with_tests: bool,
}

impl ExtractContext {
    pub fn relative_path(&self, path: &Path) -> PathBuf {
        path.strip_prefix(&self.project_root)
            .unwrap_or(path)
            .to_path_buf()
    }

    pub fn files_for_language(&self, language: &LanguageId) -> Vec<&SourceFile> {
        self.files
            .iter()
            .filter(|file| &file.language == language)
            .collect()
    }

    pub fn find_by_relative(&self, relative: &Path) -> Option<&SourceFile> {
        self.files
            .iter()
            .find(|file| file.relative_path == relative)
    }

    pub fn find_by_absolute(&self, path: &Path) -> Option<&SourceFile> {
        self.files.iter().find(|file| file.path == path)
    }
}

/// Physical and comment-aware line counts for one source file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMetrics {
    /// Count of every source line, including comments and blanks.
    pub line_count: u32,
    /// Count of source lines after comment-only lines are removed.
    pub code_line_count: u32,
}

impl FileMetrics {
    /// Count every line. Frontends that cannot see comments reuse this value.
    pub fn physical(contents: &str) -> Self {
        let line_count = physical_line_count(contents);
        Self {
            line_count,
            code_line_count: line_count,
        }
    }
}

/// Empty files have 0 lines. Otherwise the count matches `str::lines`.
pub fn physical_line_count(contents: &str) -> u32 {
    if contents.is_empty() {
        0
    } else {
        contents.lines().count() as u32
    }
}

/// Normalize a path to `/` separators for ids and facts.
pub fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
