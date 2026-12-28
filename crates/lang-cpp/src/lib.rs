//! C++ language frontend.
//!
//! Packages are directories. Namespaces are recorded on qualified type names
//! and are not required. Abstract classes (pure virtual methods, including
//! inherited unimplemented contracts) are contracts. `base_class_clause`
//! entries become implementations. Constructors are injection sites.
//!
//! Include resolution matches the C frontend: relative first, then
//! `compile_commands.json` include paths, otherwise a unique project-header
//! suffix match. Macros are not expanded. A macro before the name of a type,
//! as in `class MYLIB_EXPORT Sink`, is blanked out before the file is parsed,
//! and so is an `#if`, `#else`, or `#endif` line between the elements of an
//! initializer. A macro in place of a declaration or a statement, such as
//! `Q_OBJECT` or `TEST_CASE("adds")`, is read by its form.

mod collect;
mod contracts;
mod functions;
mod lookup;
mod pending;
mod plain;
mod resolve;
mod syntax;

use crate::pending::Pending;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceToken, UsageFacts,
};
use extract_common::c_family::{self, readable_cpp};
use extract_common::usage::usage_of;
use extract_common::{run_frontend_pipeline, FrontendHooks, FunctionSyntax, TestStyle};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct CppFrontend;

impl LanguageFrontend for CppFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn file_extensions(&self) -> &[&str] {
        &["cc", "cpp", "cxx", "hpp", "hh", "hxx", "h"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        let (files, tests) = readable_cpp(files, &tree_sitter_cpp::LANGUAGE.into());
        let mut facts = run_frontend_pipeline(&CppHooks::default(), cx, &files)?;
        tests.apply(&mut facts.functions);
        Ok(facts)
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

#[derive(Default)]
struct CppHooks {
    pending: RefCell<Pending>,
}

impl FrontendHooks for CppHooks {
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
        resolve::resolve(cx, files, &self.pending.borrow(), facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Macro)
    }
}
