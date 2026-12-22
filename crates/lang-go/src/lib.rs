//! Go language frontend for archMonitor.
//!
//! Packages are directories. `go.mod` maps import paths to them. Go has no
//! `implements`, so a type implements an interface when its methods match.

mod collect;
mod functions;
mod methods;
mod modules;
mod packages;
mod resolve;
mod syntax;

use crate::collect::{collect_file, Pending};
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, FrontendHooks, FunctionSyntax,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct GoFrontend;

impl LanguageFrontend for GoFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::go()
    }

    fn file_extensions(&self) -> &[&str] {
        &["go"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&GoHooks::default(), cx, files)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_go::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(tree_sitter_go::LANGUAGE.into(), &file.contents))
    }
}

#[derive(Default)]
struct GoHooks {
    pending: RefCell<Pending>,
}

impl FrontendHooks for GoHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::go()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_go::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        _facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        collect_file(file, tree, &mut self.pending.borrow_mut());
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        _files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        resolve::resolve(cx, self.pending.take(), facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
}
