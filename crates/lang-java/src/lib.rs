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
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId, Site,
    SourceComment, SourceFile, SourceLinks, SourceToken, UnresolvedDependency, UsageFacts,
};
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_in, DataTypes,
    FrontendHooks, FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
use std::collections::HashMap;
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

    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        let hooks = JavaHooks {
            links: Some(links),
            ..Default::default()
        };
        run_frontend_pipeline(&hooks, cx, files)
    }

    fn helper_bodies(&self, file: &SourceFile) -> Option<Vec<archmonitor_plugin_api::TestFact>> {
        let grammar = tree_sitter_java::LANGUAGE.into();
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Attribute,
        )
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
struct JavaHooks<'a> {
    pending: RefCell<Pending>,
    links: Option<&'a dyn SourceLinks>,
}

#[derive(Default)]
struct Pending {
    data_types: DataTypes,
    declarations: HashMap<Site, usize>,
    imports: Vec<(UnresolvedDependency, Vec<Site>)>,
    injections: Vec<Vec<Option<Site>>>,
}

impl FrontendHooks for JavaHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::java()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
        language
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        extract::collect_file(
            self.links,
            file,
            tree,
            facts,
            &mut self.pending.borrow_mut(),
        );
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.whole_packages = true;
        resolve::resolve(cx, files, self.pending.take(), self.links, facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Attribute)
    }
}
