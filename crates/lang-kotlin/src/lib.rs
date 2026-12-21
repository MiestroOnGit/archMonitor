//! Kotlin language frontend for archMonitor.
//!
//! Packages come from `package` headers.

mod collect;
mod packages;
mod syntax;
mod types;

use crate::collect::collect_file;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceFile,
};
use extract_common::{metrics_for_parsed_file, run_frontend_pipeline, FrontendHooks};
use tree_sitter::{Language, Tree};

pub struct KotlinFrontend;

impl LanguageFrontend for KotlinFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::kotlin()
    }

    fn file_extensions(&self) -> &[&str] {
        &["kt"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&KotlinHooks, cx, files)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_kotlin_ng::LANGUAGE.into(), &file.contents)
    }
}

struct KotlinHooks;

impl FrontendHooks for KotlinHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::kotlin()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_kotlin_ng::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        collect_file(file, tree, facts);
        Ok(())
    }

    fn resolve(
        &self,
        _cx: &ExtractContext,
        _files: &[SourceFile],
        _facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        Ok(())
    }
}
