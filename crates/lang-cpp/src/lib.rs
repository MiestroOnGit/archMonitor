//! C++ language frontend.
//!
//! Packages are directories. Namespaces are recorded on qualified type names
//! and are not required. Abstract classes (pure virtual methods, including
//! inherited unimplemented contracts) are contracts. `base_class_clause`
//! entries become implementations. Constructors are injection sites.
//!
//! Include resolution matches the C frontend: relative first, then
//! `compile_commands.json` include paths, otherwise a unique project-header
//! suffix match, then an indexed project header. Macros are not expanded.
//! A macro before a type name, as in `class MYLIB_EXPORT Sink`, is blanked out
//! before parsing, and so is an `#if`, `#else`, or `#endif` line between the elements of an
//! initializer. A macro in place of a declaration or a statement, such as
//! `Q_OBJECT` or `TEST_CASE("adds")`, is read by its form.

mod collect;
mod contracts;
mod functions;
mod lookup;
mod modules;
mod pending;
mod plain;
mod resolve;
mod syntax;

use crate::pending::Pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, TestFact, UsageFacts,
};
use extract_common::c_family::{self, readable, readable_cpp};
use extract_common::usage::usage_of;
use extract_common::{
    extract_tests, for_each_read, mentions_tests, run_frontend_pipeline, FrontendHooks,
    FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct CppFrontend;

impl LanguageFrontend for CppFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn build_regions(&self, file: &SourceFile) -> Vec<archmonitor_plugin_api::BuildRegion> {
        extract_common::conditions::directives(file, tree_sitter_cpp::LANGUAGE.into())
    }

    fn file_extensions(&self) -> &[&str] {
        &["cc", "cpp", "cxx", "cppm", "ixx", "hpp", "hh", "hxx", "h"]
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
        let grammar = tree_sitter_cpp::LANGUAGE.into();
        let files = readable(std::slice::from_ref(file), &grammar);
        let file = files.first()?;
        extract_common::helper_bodies(file, grammar, &functions::FUNCTION_SYNTAX, TestStyle::Macro)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        c_family::file_metrics(tree_sitter_cpp::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        let language = tree_sitter_cpp::LANGUAGE.into();
        Some(c_family::comments(language, &file.contents))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        let language = tree_sitter_cpp::LANGUAGE.into();
        Some(c_family::tokens(language, &file.contents))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        let grammar = tree_sitter_cpp::LANGUAGE.into();
        Some(usage_of(&c_family::CppUsage { grammar }, files))
    }
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let (mut read, names) = readable_cpp(files, &tree_sitter_cpp::LANGUAGE.into());
    let modules = modules::Modules::read(&mut read);
    let hooks = CppHooks {
        pending: RefCell::default(),
        links,
    };
    let mut facts = run_frontend_pipeline(&hooks, cx, &read)?;
    modules.resolve(&mut facts);
    names.apply(&mut facts.functions);
    facts.tests = cx.with_tests.then(|| tests_in(files));
    Ok(facts)
}

struct CppHooks<'a> {
    pending: RefCell<Pending>,
    links: Option<&'a dyn SourceLinks>,
}

impl FrontendHooks for CppHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_cpp::LANGUAGE.into()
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
        resolve::resolve(cx, files, &self.pending.borrow(), self.links, facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
}

/// The tests in these files, from a text that still has its macros. Those are the names of
/// the tests, what skips them, and many of their assertions.
fn tests_in(files: &[SourceFile]) -> Vec<TestFact> {
    let style = TestStyle::Macro;
    let files = files.iter().filter(|file| mentions_tests(file, style));
    let files: Vec<SourceFile> = files.cloned().collect();
    let language = tree_sitter_cpp::LANGUAGE.into();
    let mut tests = Vec::new();
    for_each_read(
        &readable(&files, &language),
        &language,
        |file, tree| extract_tests(file, tree, &functions::FUNCTION_SYNTAX, style),
        |found| tests.extend(found),
    );
    tests
}
