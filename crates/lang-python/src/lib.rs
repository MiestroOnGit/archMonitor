//! Python language frontend.
//!
//! Packages are directories (and the modules they contain). Contracts are
//! detected structurally: a class is a contract when it inherits `ABC` or
//! `Protocol`, uses `metaclass=ABCMeta`, declares `@abstractmethod`, or leaves an
//! inherited abstract method undefined. A `Protocol` without methods, or with
//! only `__call__`, is not one. A class implements a `Protocol` when it has all
//! its methods by name.
//!
//! Limits of structural `ABC`/`Protocol` detection:
//! - Dynamic bases (`class C(factory()):`) are not treated as contracts.
//! - `ABC`/`Protocol` imported under an alias is recognized only when the
//!   import is visible in the same file.
//! - Runtime imports need an unshadowed built-in, a literal and a unique local module.

mod collect;
mod contracts;
mod exports;
mod functions;
mod lookup;
mod modules;
mod packages;
mod pending;
mod resolve;
mod syntax;
mod usage;

use crate::pending::Pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, UsageFacts,
};
use extract_common::usage::usage_of;
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_in, FrontendHooks,
    FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct PythonFrontend;

impl LanguageFrontend for PythonFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::python()
    }

    fn file_extensions(&self) -> &[&str] {
        &["py"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&PythonHooks::default(), cx, files)
    }

    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        let hooks = PythonHooks {
            links: Some(links),
            ..PythonHooks::default()
        };
        run_frontend_pipeline(&hooks, cx, files)
    }

    fn helper_bodies(&self, file: &SourceFile) -> Option<Vec<archmonitor_plugin_api::TestFact>> {
        let grammar = tree_sitter_python::LANGUAGE.into();
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Name("test"),
        )
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_python::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_python::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_in(
            tree_sitter_python::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage_of(&usage::PythonUsage, files))
    }
}

#[derive(Default)]
struct PythonHooks<'a> {
    pending: RefCell<Pending>,
    links: Option<&'a dyn SourceLinks>,
}

impl FrontendHooks for PythonHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::python()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        collect::collect_file(
            file,
            tree,
            facts,
            &mut self.pending.borrow_mut(),
            self.links,
        );
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        resolve::resolve(cx, files, &mut self.pending.borrow_mut(), facts, self.links);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Name("test"))
    }
}
