//! JavaScript language frontend for archMonitor.
//!
//! Packages are directories. ES imports and CommonJS `require` calls are
//! resolved through relative paths and `jsconfig`/`tsconfig` aliases.
//! Unresolved specifiers stay unresolved and are never guessed into edges.

mod extract;
mod resolve;

use crate::extract::{collect_file, collect_packages, PendingFacts};
use crate::resolve::resolve_pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, UsageFacts,
};
use extract_common::ecma::{EcmaUsage, FUNCTION_SYNTAX};
use extract_common::usage::usage_of;
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_in, FrontendHooks,
    FunctionSyntax, TestStyle,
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
        let grammar = tree_sitter_javascript::LANGUAGE.into();
        extract_common::helper_bodies(file, grammar, &FUNCTION_SYNTAX, TestStyle::Call)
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

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_in(
            tree_sitter_javascript::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage(files, None))
    }

    fn usage_with_links(
        &self,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Option<UsageFacts> {
        Some(usage(files, Some(links)))
    }
}

fn usage(files: &[SourceFile], links: Option<&dyn SourceLinks>) -> UsageFacts {
    let syntax = EcmaUsage {
        routes: extract_common::ecma::AliasRoutes::new(files),
        links,
        language: LanguageId::javascript(),
        peers: &["typescript"],
        is_typed: false,
        grammar: |_| tree_sitter_javascript::LANGUAGE.into(),
        script: |_| None,
    };
    usage_of(&syntax, files)
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let hooks = JavaScriptHooks {
        links,
        pending: RefCell::new(PendingFacts {
            packages: collect_packages(files, &LanguageId::javascript()),
            ..PendingFacts::default()
        }),
    };
    run_frontend_pipeline(&hooks, cx, files)
}

struct JavaScriptHooks<'a> {
    links: Option<&'a dyn SourceLinks>,
    pending: RefCell<PendingFacts>,
}

impl FrontendHooks for JavaScriptHooks<'_> {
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
        resolve_pending(cx, &LanguageId::javascript(), pending, facts, self.links);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Call)
    }
}
