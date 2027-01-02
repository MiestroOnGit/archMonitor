//! C# language frontend for archMonitor.
//!
//! Packages come from `namespace` declarations, including file-scoped
//! namespaces. The frontend extracts types, nested types, implementations,
//! constructor and `[Inject]` injection, and resolves `using` directives
//! against the analyzed project.

mod arity;
mod extract;
mod functions;
mod implementations;
mod imports;
mod index;
mod injections;
mod names;
mod packages;
mod partials;
mod projects;
mod references;
mod resolve;
mod syntax;
mod usage;
mod values;
mod walker;

use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, UsageFacts,
};
use extract::Declared;
use extract_common::usage::usage_of;
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_in, FrontendHooks,
    FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct CSharpFrontend;

impl LanguageFrontend for CSharpFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::csharp()
    }

    fn is_manifest(&self, path: &std::path::Path) -> bool {
        path.extension()
            .is_some_and(|name| name.eq_ignore_ascii_case("csproj"))
    }

    fn build_modules(
        &self,
        manifests: &[SourceFile],
        files: &[SourceFile],
        notes: &mut Vec<String>,
    ) -> Vec<archmonitor_plugin_api::BuildModule> {
        manifests
            .iter()
            .filter(|f| self.is_manifest(&f.relative_path))
            .filter_map(|f| projects::read(f, files, notes))
            .collect()
    }

    fn build_regions(&self, file: &SourceFile) -> Vec<archmonitor_plugin_api::BuildRegion> {
        extract_common::conditions::directives(file, tree_sitter_c_sharp::LANGUAGE.into())
    }

    fn file_extensions(&self) -> &[&str] {
        &["cs"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&CSharpHooks::default(), cx, files)
    }

    fn extract_with_links(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) -> Result<LanguageFacts, FrontendError> {
        let hooks = CSharpHooks {
            links: Some(links),
            ..Default::default()
        };
        run_frontend_pipeline(&hooks, cx, files)
    }

    fn helper_bodies(&self, file: &SourceFile) -> Option<Vec<archmonitor_plugin_api::TestFact>> {
        let grammar = tree_sitter_c_sharp::LANGUAGE.into();
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Attribute,
        )
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_c_sharp::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_c_sharp::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_in(
            tree_sitter_c_sharp::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage_of(&usage::CSharpUsage, files))
    }
}

#[derive(Default)]
struct CSharpHooks<'a> {
    links: Option<&'a dyn SourceLinks>,
    declared: RefCell<Declared>,
}

impl FrontendHooks for CSharpHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::csharp()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        let language: tree_sitter::Language = tree_sitter_c_sharp::LANGUAGE.into();
        language
    }

    fn collect_file(
        &self,
        cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        extract::collect_file(
            cx,
            file,
            tree,
            facts,
            &mut self.declared.borrow_mut(),
            self.links,
        );
        Ok(())
    }

    fn resolve(
        &self,
        _cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.whole_packages = true;
        resolve::resolve(files, &self.declared.borrow(), facts, self.links);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Attribute)
    }
}
