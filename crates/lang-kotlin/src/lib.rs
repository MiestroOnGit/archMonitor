//! Kotlin language frontend for archMonitor.
//!
//! Packages come from `package` headers. Imports resolve against the Kotlin
//! files of the project first and against its Java files second.

mod aliases;
mod collect;
mod functions;
mod index;
mod injections;
mod multiplatform;
mod newer_syntax;
mod packages;
mod references;
mod resolve;
mod syntax;
mod tokens;
mod type_bodies;
mod types;
mod usage;
mod when_guards;

use crate::collect::{collect_file, PendingFile};
use crate::newer_syntax::{readable, readable_text};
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
        run_frontend_pipeline(&KotlinHooks::default(), cx, &readable(files))
    }

    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        let hooks = KotlinHooks {
            links: Some(links),
            ..Default::default()
        };
        run_frontend_pipeline(&hooks, cx, &readable(files))
    }

    fn helper_bodies(&self, file: &SourceFile) -> Option<Vec<archmonitor_plugin_api::TestFact>> {
        let grammar = tree_sitter_kotlin_ng::LANGUAGE.into();
        let files = readable(std::slice::from_ref(file));
        let file = files.first()?;
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Attribute,
        )
    }

    // The grammar loses the comments behind code that it cannot read, so both of
    // these read the text that `extract` reads.
    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        let source = readable_text(&file.contents);
        metrics_for_parsed_file(tree_sitter_kotlin_ng::LANGUAGE.into(), &source)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        let source = readable_text(&file.contents);
        Some(comments_in(tree_sitter_kotlin_ng::LANGUAGE.into(), &source))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        let source = readable_text(&file.contents);
        Some(tokens_in(tree_sitter_kotlin_ng::LANGUAGE.into(), &source))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage_of(&usage::KotlinUsage, files))
    }
}

#[derive(Default)]
struct KotlinHooks<'a> {
    links: Option<&'a dyn SourceLinks>,
    pending: RefCell<Vec<PendingFile>>,
}

impl FrontendHooks for KotlinHooks<'_> {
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
        let pending = collect_file(file, tree, facts);
        self.pending.borrow_mut().push(pending);
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        _files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.whole_packages = true;
        resolve::resolve(cx, self.pending.take(), facts, self.links);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Attribute)
    }
}
