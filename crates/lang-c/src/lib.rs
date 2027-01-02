//! C language frontend.
//!
//! Packages are directories. Facts cover `#include` edges and nested
//! structs/unions. C has no interface or injection facts.
//!
//! Include resolution: relative to the including file first; then
//! `compile_commands.json` include paths when that file exists; otherwise a
//! unique project-header suffix match, which `<string.h>` and other system
//! headers in angle brackets never take. A source link can identify a project
//! header when that search fails.
//! Macros are not expanded. A macro before the name of a type, as in
//! `struct PACKED point`, is blanked out before the file is parsed, and so is an
//! `#if`, `#else`, or `#endif` line between the elements of an initializer.

mod collect;
mod functions;

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, UsageFacts,
};
use extract_common::c_family::{
    self, build_directory_packages, readable, resolve_includes, PendingInclude,
};
use extract_common::usage::usage_of;
use extract_common::{run_frontend_pipeline, FrontendHooks, FunctionSyntax, TestStyle};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct CFrontend;

impl LanguageFrontend for CFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::c()
    }

    fn build_regions(&self, file: &SourceFile) -> Vec<archmonitor_plugin_api::BuildRegion> {
        extract_common::conditions::directives(file, tree_sitter_c::LANGUAGE.into())
    }

    fn file_extensions(&self) -> &[&str] {
        &["c", "h"]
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
        let grammar = tree_sitter_c::LANGUAGE.into();
        let files = readable(std::slice::from_ref(file), &grammar);
        let file = files.first()?;
        extract_common::helper_bodies(file, grammar, &functions::FUNCTION_SYNTAX, TestStyle::Macro)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        c_family::file_metrics(tree_sitter_c::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        let language = tree_sitter_c::LANGUAGE.into();
        Some(c_family::comments(language, &file.contents))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        let language = tree_sitter_c::LANGUAGE.into();
        Some(c_family::tokens(language, &file.contents))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        let grammar = tree_sitter_c::LANGUAGE.into();
        Some(usage_of(&c_family::CUsage { grammar }, files))
    }
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let files = readable(files, &tree_sitter_c::LANGUAGE.into());
    let hooks = CHooks {
        pending: RefCell::default(),
        links,
    };
    run_frontend_pipeline(&hooks, cx, &files)
}

struct CHooks<'a> {
    pending: RefCell<Vec<PendingInclude>>,
    links: Option<&'a dyn SourceLinks>,
}

impl FrontendHooks for CHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::c()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_c::LANGUAGE.into()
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
        facts.packages = build_directory_packages(LanguageId::c(), files);
        resolve_includes(
            &LanguageId::c(),
            cx,
            files,
            &self.pending.borrow(),
            self.links,
            facts,
        );
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Macro)
    }
}
