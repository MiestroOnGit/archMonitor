//! Java language frontend for archMonitor.
//!
//! Packages come from `package` declarations. The frontend extracts types,
//! nested types, implementations, constructor and field injection, and resolves
//! imports against the analyzed project.

mod extract;
mod functions;
mod implementations;
mod imports;
mod index;
mod injections;
mod lombok;
mod names;
mod packages;
mod references;
mod resolve;
mod syntax;
mod walker;

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, FrontendHooks, FunctionSyntax,
};
use tree_sitter::{Language, Tree};

pub struct JavaFrontend;

impl LanguageFrontend for JavaFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::java()
    }

    fn file_extensions(&self) -> &[&str] {
        &["java"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(self, cx, files)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_java::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_java::LANGUAGE.into(),
            &file.contents,
        ))
    }
}

impl FrontendHooks for JavaFrontend {
    fn language_id(&self) -> LanguageId {
        LanguageId::java()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
        language
    }

    fn collect_file(
        &self,
        cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        extract::collect_file(cx, file, tree, facts);
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        resolve::resolve(cx, files, facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
}
