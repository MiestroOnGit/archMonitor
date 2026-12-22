//! JavaScript language frontend for archMonitor.
//!
//! Packages are directories. ES imports and CommonJS `require` calls are
//! resolved through relative paths and `jsconfig`/`tsconfig` aliases.
//! Unresolved specifiers stay unresolved and are never guessed into edges.

mod config;
mod extract;
mod functions;
mod jsonc;
mod paths;
mod resolve;

use crate::extract::{collect_file, collect_packages, PendingFacts};
use crate::resolve::resolve_pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, FrontendHooks, FunctionSyntax,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct JavaScriptFrontend;

impl LanguageFrontend for JavaScriptFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::javascript()
    }

    fn file_extensions(&self) -> &[&str] {
        &["js", "jsx", "mjs", "cjs"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        let hooks = JavaScriptHooks {
            pending: RefCell::new(PendingFacts {
                packages: collect_packages(files, &LanguageId::javascript()),
                ..PendingFacts::default()
            }),
        };
        run_frontend_pipeline(&hooks, cx, files)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_javascript::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_javascript::LANGUAGE.into(),
            &file.contents,
        ))
    }
}

struct JavaScriptHooks {
    pending: RefCell<PendingFacts>,
}

impl FrontendHooks for JavaScriptHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::javascript()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_javascript::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        _facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        collect_file(
            file,
            tree,
            &LanguageId::javascript(),
            &mut self.pending.borrow_mut(),
        );
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        _files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        let pending = self.pending.replace(PendingFacts::default());
        resolve_pending(cx, &LanguageId::javascript(), pending, facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
}
