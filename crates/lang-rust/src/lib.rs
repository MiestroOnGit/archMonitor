//! Rust language frontend for archMonitor.
//!
//! Packages are modules. Crate roots come from `Cargo.toml`. Traits are contracts,
//! `impl Trait for Type` is an implementation, and injection is `new`/`from_*`
//! constructor parameters only.

mod cargo;
mod collect;
mod crate_target;
mod functions;
mod index;
mod infer;
mod inject;
mod lookup;
mod manifest;
mod mods;
mod modules;
mod paths;
mod pending;
mod resolve;
mod scope;
mod targets;
mod types;
mod uses;
mod workspace;

use crate::cargo::discover_crates;
use crate::collect::collect_file;
use crate::index::ModuleIndex;
use crate::modules::build_module_index;
use crate::paths::gated_children;
use crate::paths::normalize_rel;
use crate::pending::Collected;
use crate::resolve::resolve_facts;
use crate::uses::inline::collect_inline_paths;
use archmonitor_plugin_api::{
    ExtractContext, FileMetrics, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    SourceComment, SourceFile, SourceLinks, SourceToken, UsageFacts,
};
use extract_common::usage::usage_of;
use extract_common::{
    comments_in, metrics_for_parsed_file, run_frontend_pipeline, tokens_with, FrontendHooks,
    FunctionSyntax, TestStyle,
};
use std::cell::RefCell;
use tree_sitter::{Language, Tree};

pub struct RustFrontend;

impl LanguageFrontend for RustFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::rust()
    }

    fn is_manifest(&self, path: &std::path::Path) -> bool {
        path.file_name().is_some_and(|name| name == "Cargo.toml")
    }

    fn build_modules(
        &self,
        manifests: &[SourceFile],
        files: &[SourceFile],
        notes: &mut Vec<String>,
    ) -> Vec<archmonitor_plugin_api::BuildModule> {
        workspace::references::read(manifests, files, notes)
    }

    fn module_loads(&self, file: &SourceFile) -> Vec<(u32, String)> {
        mods::loads(file)
    }

    fn build_regions(&self, file: &SourceFile) -> Vec<archmonitor_plugin_api::BuildRegion> {
        paths::build::regions(file)
    }

    fn file_extensions(&self) -> &[&str] {
        &["rs"]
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
        let grammar = tree_sitter_rust::LANGUAGE.into();
        extract_common::helper_bodies(
            file,
            grammar,
            &functions::FUNCTION_SYNTAX,
            TestStyle::Attribute,
        )
    }

    fn file_metrics(&self, file: &SourceFile) -> FileMetrics {
        metrics_for_parsed_file(tree_sitter_rust::LANGUAGE.into(), &file.contents)
    }

    fn comments(&self, file: &SourceFile) -> Option<Vec<SourceComment>> {
        Some(comments_in(
            tree_sitter_rust::LANGUAGE.into(),
            &file.contents,
        ))
    }

    fn tokens(&self, file: &SourceFile) -> Option<Vec<SourceToken>> {
        Some(tokens_with(
            tree_sitter_rust::LANGUAGE.into(),
            &file.contents,
            |node| gated_children(node, &file.contents),
        ))
    }

    fn usage(&self, files: &[SourceFile]) -> Option<UsageFacts> {
        Some(usage_of(&functions::usage::RustUsage, files))
    }
}

fn extract(
    cx: &ExtractContext,
    files: &[SourceFile],
    links: Option<&dyn SourceLinks>,
) -> Result<LanguageFacts, FrontendError> {
    let normalized: Vec<SourceFile> = files
        .iter()
        .map(|file| {
            let mut file = file.clone();
            file.relative_path = normalize_rel(&file.relative_path);
            file
        })
        .collect();
    let rust_paths: Vec<_> = normalized
        .iter()
        .map(|file| file.relative_path.clone())
        .collect();
    let crates = discover_crates(&cx.project_root, &rust_paths);
    let index = build_module_index(&crates, &normalized);
    let hooks = RustHooks {
        index: RefCell::new(index),
        collected: RefCell::new(Collected::default()),
    };
    let mut facts = run_frontend_pipeline(&hooks, cx, &normalized)?;
    let index = hooks.index.into_inner();
    let mut collected = hooks.collected.into_inner();
    if let Some(links) = links {
        collected.link_aliases(links);
    }
    resolve_facts(&index, &collected, &mut facts, links);
    facts.test_files = index.test_files.into_iter().collect();
    Ok(facts)
}

struct RustHooks {
    index: RefCell<ModuleIndex>,
    collected: RefCell<Collected>,
}

impl FrontendHooks for RustHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::rust()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        _facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        let mut collected = self.collected.borrow_mut();
        let index = self.index.borrow();
        collect_file(&index, file, tree, &mut collected);
        collect_inline_paths(&index, file, &file.relative_path, tree, &mut collected);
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

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }

    fn test_style(&self) -> Option<TestStyle> {
        Some(TestStyle::Attribute)
    }
}
