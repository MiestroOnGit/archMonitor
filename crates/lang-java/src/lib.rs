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
mod usage;
mod walker;

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceToken, UsageFacts,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_in, DataTypes,
    FrontendHooks, FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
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
        run_frontend_pipeline(&JavaHooks::default(), cx, files)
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

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_in(tree_sitter_java::LANGUAGE.into(), &file.contents))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage::usage(files))
    }
}

#[derive(Default)]
struct JavaHooks {
    data_types: RefCell<DataTypes>,
}

impl FrontendHooks for JavaHooks {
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
        extract::collect_file(cx, file, tree, facts, &mut self.data_types.borrow_mut());
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.whole_packages = true;
        resolve::resolve(cx, files, &self.data_types.borrow(), facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Attribute)
    }
}
