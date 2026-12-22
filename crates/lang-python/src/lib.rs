//! Python language frontend.
//!
//! Packages are directories (and the modules they contain). Contracts are
//! detected structurally: a class is a contract when it inherits `ABC` or
//! `Protocol`, uses `metaclass=ABCMeta`, declares `@abstractmethod`, or
//! inherits a project contract without defining methods of its own.
//!
//! Limits of structural `ABC`/`Protocol` detection:
//! - Dynamic bases (`class C(factory()):`) are not treated as contracts.
//! - `ABC`/`Protocol` imported under an alias is recognized only when the
//!   import is visible in the same file.
//! - `ABC.register` virtual subclasses are not implementations.
//! - Protocol structural subtyping without an explicit base is not recorded.
//! - `importlib` and other runtime imports stay unresolved.

mod collect;
mod functions;
mod modules;
mod packages;
mod pending;
mod resolve;
mod syntax;

use crate::pending::Pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, FrontendHooks, FunctionSyntax,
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

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_python::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_python::LANGUAGE.into(),
            &file.contents,
        ))
    }
}

#[derive(Default)]
struct PythonHooks {
    pending: RefCell<Pending>,
}

impl FrontendHooks for PythonHooks {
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
        collect::collect_file(file, tree, facts, &mut self.pending.borrow_mut());
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        resolve::resolve(cx, files, &self.pending.borrow(), facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
}
