use crate::context::{ExtractContext, FileMetrics, SourceFile};
use crate::facts::{LanguageFacts, UsageFacts};
use crate::ids::LanguageId;
use std::ops::Range;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// A token in the original file, in UTF-8 bytes from the start of the file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Site {
    pub file: PathBuf,
    pub bytes: Range<usize>,
}

impl Site {
    pub fn new(file: &Path, bytes: Range<usize>) -> Self {
        Self {
            file: file.to_path_buf(),
            bytes,
        }
    }
}

/// Project declarations that an index can identify without guessing.
/// The frontend decides which source tokens may express a dependency.
pub trait SourceLinks: Sync {
    fn definition(&self, use_site: &Site) -> Option<Site>;

    /// Preserve compatibility with frontends supplying only the original lookups.
    fn probe(&self, request: crate::LinkRequest<'_>) -> crate::Candidates {
        use crate::{Candidates, LinkQuestion::*};
        let site = request.token;
        let mut result = Candidates::default();
        match request.question {
            Module => result.module = self.module_file(site),
            Declarations => result.sites = self.declarations(site),
            Implementations => result.sites = self.implementation_targets(site),
            Definition => result.sites.extend(self.definition(site)),
        }
        result
    }

    /// Decline only this question when a declaration fails the language's checks.
    fn finish(&self, request: crate::LinkRequest<'_>, accepted: bool) {
        if !accepted {
            self.rejected(request.token);
        }
    }

    fn reference(&self, site: &Site, consumer: crate::LinkUse, local: bool) -> Option<Site> {
        self.probe(crate::LinkRequest::new(
            site,
            consumer,
            crate::LinkQuestion::Definition,
            local,
        ))
        .unique()
    }
    fn parts(&self, site: &Site, consumer: crate::LinkUse, local: bool) -> Vec<Site> {
        self.probe(crate::LinkRequest::new(
            site,
            consumer,
            crate::LinkQuestion::Declarations,
            local,
        ))
        .sites
    }
    /// Resolving this local alias also needs a link from its right-hand side.
    fn local_alias(&self, _declaration: &Site, _target: &Site) {}
    fn test_target(&self, site: &Site, _local: bool) -> Option<Site> {
        self.definition(site)
    }
    /// All declarations of one symbol, for package names and partial types.
    fn declarations(&self, site: &Site) -> Vec<Site> {
        self.definition(site).into_iter().collect()
    }
    fn project_declarations(&self, site: &Site) -> Vec<Site> {
        self.declarations(site)
    }
    /// A local reference that needs the index to identify its declaration.
    fn project_definition(&self, site: &Site) -> Option<Site> {
        self.definition(site)
    }
    /// A local data type that needs resolution before classifying an injection.
    fn project_data(&self, site: &Site) -> Option<Site> {
        self.project_definition(site)
    }
    /// The import is erased and can be skipped by the cycle rule.
    fn type_only_import(&self, _site: &Site) {}
    /// A local import that needs the index to identify its destination.
    fn project_module(&self, site: &Site) -> Option<PathBuf> {
        self.module_file(site)
    }
    /// An indexed destination failed the language's checks.
    fn rejected(&self, _site: &Site) {}
    /// The file directly imported at the module specifier, including any quotes.
    fn module_file(&self, specifier: &Site) -> Option<PathBuf>;
    /// Each distinct declaration the type at this site implements.
    fn implementation_targets(&self, implementor: &Site) -> Vec<Site>;
}

/// Language strategy. Core iterates frontends and never switches on syntax.
pub trait LanguageFrontend: Send + Sync {
    fn id(&self) -> LanguageId;
    fn file_extensions(&self) -> &[&str];
    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError>;

    /// Which manifests to collect alongside source files when checking build rules.
    fn is_manifest(&self, _path: &Path) -> bool {
        false
    }

    /// Read declared dependencies without evaluating a build script.
    fn build_modules(
        &self,
        _manifests: &[SourceFile],
        _files: &[SourceFile],
        _notes: &mut Vec<String>,
    ) -> Vec<crate::BuildModule> {
        vec![]
    }

    /// File-loading declarations in a projected source, identified by line and target.
    fn module_loads(&self, _file: &SourceFile) -> Vec<(u32, String)> {
        vec![]
    }

    /// Source regions that only some builds compile.
    fn build_regions(&self, _file: &SourceFile) -> Vec<crate::BuildRegion> {
        Vec::new()
    }

    /// A source-only frontend can reuse its facts when a comparison retries
    /// with fewer indexed answers. External JSON plugins cannot see the index.
    fn source_only(&self) -> bool {
        false
    }

    /// Use project links where the language can resolve a source construct more precisely.
    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        _links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        self.extract(cx, files)
    }

    /// Read helper bodies when a linked test calls a function in a file that
    /// had no test markers. None means the frontend cannot recover the body.
    fn helper_bodies(&self, _file: &SourceFile) -> Option<Vec<crate::TestFact>> {
        None
    }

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

    /// Disambiguate uses when the index identifies an imported name.
    fn usage_with_links(
        &self,
        files: &[SourceFile],
        _links: &dyn SourceLinks,
    ) -> Option<UsageFacts> {
        self.usage(files)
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
