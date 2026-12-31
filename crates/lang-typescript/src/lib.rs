//! TypeScript/TSX language frontend for archMonitor.
//!
//! Packages are directories. Abstract classes and interfaces with methods are
//! contracts, except those that describe code outside the project.
//! Imports resolve through relative paths, `tsconfig`/`jsconfig` aliases, and
//! `baseUrl`. Unresolved specifiers stay unresolved and are never guessed into
//! project edges.

mod component;
mod contracts;
mod extract;
mod heritage;
mod imports;
mod injections;
mod literals;
mod merged;
mod packages;
mod pending;
mod resolve;
mod syntax;

use crate::extract::collect_file;
use crate::packages::collect_packages;
use crate::pending::PendingFacts;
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
use std::collections::HashMap;
use std::path::PathBuf;
use tree_sitter::{Language, Tree};

pub struct TypeScriptFrontend;

impl LanguageFrontend for TypeScriptFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::typescript()
    }

    fn file_extensions(&self) -> &[&str] {
        &["ts", "tsx", "mts", "cts", "vue", "svelte"]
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
        let grammar = typescript_language(file);
        let script = component::script_in_place(file).map(|contents| SourceFile {
            contents,
            ..file.clone()
        });
        let file = script.as_ref().unwrap_or(file);
        extract_common::helper_bodies(file, grammar, &FUNCTION_SYNTAX, TestStyle::Call)
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        let script = component::script_source(file);
        let source = script.as_deref().unwrap_or(&file.contents);
        metrics_for_parsed_file(typescript_language(file), source)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        let script = component::script_source(file);
        let source = script.as_deref().unwrap_or(&file.contents);
        let mut comments = component::markup_comments(file);
        comments.extend(comments_in(typescript_language(file), source));
        Some(comments)
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        let script = component::script_source(file);
        let source = script.as_deref().unwrap_or(&file.contents);
        Some(tokens_in(typescript_language(file), source))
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
        language: LanguageId::typescript(),
        peers: &["javascript"],
        is_typed: true,
        grammar: typescript_language,
        script: component::script_in_place,
    };
    usage_of(&syntax, files)
}

fn typescript_language(file: &SourceFile) -> Language {
    let extension = file
        .relative_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("ts");
    if extension == "tsx" {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    } else {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    }
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let (files, scripts) = component::script_only(files);
    let hooks = TypeScriptHooks {
        links,
        scripts,
        pending: RefCell::new(PendingFacts {
            packages: collect_packages(&files, &LanguageId::typescript()),
            ..PendingFacts::default()
        }),
    };
    run_frontend_pipeline(&hooks, cx, &files)
}

struct TypeScriptHooks<'a> {
    scripts: HashMap<PathBuf, component::ScriptMap>,
    links: Option<&'a dyn SourceLinks>,
    pending: RefCell<PendingFacts>,
}

impl FrontendHooks for TypeScriptHooks<'_> {
    fn language_id(&self) -> LanguageId {
        LanguageId::typescript()
    }

    fn language_for_file(&self, file: &SourceFile) -> Language {
        typescript_language(file)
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
            &LanguageId::typescript(),
            &mut self.pending.borrow_mut(),
            self.links,
            self.scripts.get(&file.relative_path),
        );
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        _files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        if cx.with_tests && !self.scripts.is_empty() {
            restore_sites(facts, &self.scripts);
        }
        let pending = self.pending.replace(PendingFacts::default());
        resolve_pending(cx, &LanguageId::typescript(), pending, facts, self.links);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Call)
    }
}

/// A generated import for a script src can shift later tokens. Only use
/// declarations and calls copied from the original script blocks.
fn restore_sites(facts: &mut LanguageFacts, scripts: &HashMap<PathBuf, component::ScriptMap>) {
    for function in &mut facts.functions {
        if let Some(map) = scripts.get(&function.file) {
            function.declaration = function
                .declaration
                .take()
                .and_then(|(span, signature)| Some((map.original(span)?, signature)));
        }
    }
    for test in facts.tests.iter_mut().flatten() {
        let Some(map) = scripts.get(&test.file) else {
            continue;
        };
        test.declaration = test.declaration.take().and_then(|span| map.original(span));
        test.call_sites.retain_mut(|call| {
            let Some(bytes) = map.original(call.bytes.clone()) else {
                return false;
            };
            call.bytes = bytes;
            true
        });
    }
}
