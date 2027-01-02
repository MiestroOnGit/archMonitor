//! Go language frontend for archMonitor.
//!
//! Packages are directories. `go.mod` maps import paths to them. Go has no
//! `implements`, so a type implements an interface when its methods match.

mod build;
mod clauses;
mod collect;
mod functions;
mod methods;
mod modules;
mod newer_syntax;
mod packages;
mod resolve;
mod signatures;
mod surface;
mod syntax;
mod usage;

use crate::clauses::directory_clauses;
use crate::collect::{collect_file, Pending};
use crate::newer_syntax::readable;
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

pub struct GoFrontend;

impl LanguageFrontend for GoFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::go()
    }

    fn build_regions(&self, file: &SourceFile) -> Vec<archmonitor_plugin_api::BuildRegion> {
        build::regions(file)
    }

    fn file_extensions(&self) -> &[&str] {
        &["go"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        extract(cx, files, None)
    }

    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        extract(cx, files, Some(links))
    }

    fn helper_bodies(&self, file: &SourceFile) -> Option<Vec<archmonitor_plugin_api::TestFact>> {
        let grammar = tree_sitter_go::LANGUAGE.into();
        let files = readable(std::slice::from_ref(file));
        let file = files.first()?;
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Name("Test"),
        )
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_go::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(tree_sitter_go::LANGUAGE.into(), &file.contents))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_in(tree_sitter_go::LANGUAGE.into(), &file.contents))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage_of(&usage::GoUsage, files))
    }
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let files = &readable(files);
    let hooks = GoHooks {
        links,
        pending: RefCell::new(Pending {
            dir_clauses: directory_clauses(files),
            ..Pending::default()
        }),
    };
    run_frontend_pipeline(&hooks, cx, files)
}

struct GoHooks<'a> {
    links: Option<&'a dyn SourceLinks>,
    pending: RefCell<Pending>,
}

impl FrontendHooks for GoHooks<'_> {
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
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        collect_file(file, tree, &mut self.pending.borrow_mut(), facts);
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
        Some(TestStyle::Name("Test"))
    }
}
