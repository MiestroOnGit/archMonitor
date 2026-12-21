use crate::functions::{extract_functions, FunctionSyntax};
use crate::ts::{collect_error_diagnostics, parse_source, ParseFailure};
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, FunctionFact, LanguageFacts, LanguageId, ParseDiagnostic,
    SourceFile,
};
use rayon::prelude::*;
use tree_sitter::{Language, Tree};

/// Trees held in memory at a time.
const PARSE_BATCH: usize = 256;

/// Language hooks filled in by each frontend. The pipeline sequence stays one path:
/// parse file, collect declarations, resolve dependencies, emit facts, attach diagnostics.
pub trait FrontendHooks {
    fn language_id(&self) -> LanguageId;
    fn language_for_file(&self, file: &SourceFile) -> Language;

    fn collect_file(
        &self,
        cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError>;

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError>;

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        None
    }
}

pub fn run_frontend_pipeline<H: FrontendHooks>(
    hooks: &H,
    cx: &ExtractContext,
    files: &[SourceFile],
) -> Result<LanguageFacts, FrontendError> {
    let mut facts = LanguageFacts::new(hooks.language_id());
    let syntax = hooks.function_syntax();
    let read =
        |file: &SourceFile, tree: Result<Tree, ParseFailure>| ParsedFile::new(file, tree, syntax);
    in_batches(
        files,
        |file| hooks.language_for_file(file),
        read,
        |file, parsed| {
            facts.diagnostics.extend(parsed.diagnostics);
            if let Some(tree) = parsed.tree {
                hooks.collect_file(cx, file, &tree, &mut facts)?;
            }
            facts.functions.extend(parsed.functions);
            Ok(())
        },
    )?;
    hooks.resolve(cx, files, &mut facts)?;
    Ok(facts)
}

/// Parse files once more for a second pass, and visit them in order. A file that
/// does not parse is skipped, as the first pass reported it.
pub fn for_each_parsed(
    files: &[SourceFile],
    language: &Language,
    mut visit: impl FnMut(&SourceFile, &Tree),
) {
    let done: Result<(), FrontendError> = in_batches(
        files,
        |_| language.clone(),
        |_, tree| tree.ok(),
        |file, tree| {
            if let Some(tree) = tree {
                visit(file, &tree);
            }
            Ok(())
        },
    );
    debug_assert!(done.is_ok());
}

/// Everything that one file yields on its own.
struct ParsedFile {
    tree: Option<Tree>,
    diagnostics: Vec<ParseDiagnostic>,
    functions: Vec<FunctionFact>,
}

impl ParsedFile {
    fn new(
        file: &SourceFile,
        tree: Result<Tree, ParseFailure>,
        syntax: Option<&FunctionSyntax>,
    ) -> Self {
        match tree {
            Ok(tree) => Self {
                diagnostics: collect_error_diagnostics(file, &tree),
                functions: syntax
                    .map(|syntax| extract_functions(file, &tree, syntax))
                    .unwrap_or_default(),
                tree: Some(tree),
            },
            Err(err) => Self {
                tree: None,
                diagnostics: vec![ParseDiagnostic {
                    file: file.relative_path.clone(),
                    line: None,
                    message: err.to_string(),
                }],
                functions: Vec::new(),
            },
        }
    }
}

/// Parse and `read` files on all cores, then `collect` them in file order, so
/// the result is the same on every run.
fn in_batches<T: Send>(
    files: &[SourceFile],
    language: impl Fn(&SourceFile) -> Language,
    read: impl Fn(&SourceFile, Result<Tree, ParseFailure>) -> T + Sync,
    mut collect: impl FnMut(&SourceFile, T) -> Result<(), FrontendError>,
) -> Result<(), FrontendError> {
    for batch in files.chunks(PARSE_BATCH) {
        let languages: Vec<Language> = batch.iter().map(&language).collect();
        let parsed: Vec<T> = batch
            .par_iter()
            .zip(languages)
            .map(|(file, language)| read(file, parse_source(language, &file.contents)))
            .collect();
        for (file, item) in batch.iter().zip(parsed) {
            collect(file, item)?;
        }
    }
    Ok(())
}
