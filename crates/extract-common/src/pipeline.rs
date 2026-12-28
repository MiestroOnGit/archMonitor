use crate::functions::{extract_functions, extract_tests, FunctionSyntax, TestStyle};
use crate::ts::{collect_error_diagnostics, parse_source, ParseFailure};
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, FunctionFact, LanguageFacts, LanguageId, ParseDiagnostic,
    SourceFile, TestFact,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;
use tree_sitter::{Language, Tree};

/// Files whose trees are in memory at a time. A tree takes some fifty times the
/// memory of its source, so large files make smaller batches.
const BATCH_FILES: usize = 256;
const BATCH_BYTES: usize = 4 << 20;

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

    /// How the language marks a test. `None` reports no tests at all.
    fn test_style(&self) -> Option<TestStyle> {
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
    let style = hooks.test_style().filter(|_| cx.with_tests);
    facts.tests = style.map(|_| Vec::new());
    let originals = style.map_or_else(HashMap::new, |_| originals(cx));
    let read = |file: &SourceFile, tree: Result<Tree, ParseFailure>| {
        let original = originals.get(file.relative_path.as_path());
        ParsedFile::new(file, original.unwrap_or(&file), tree, syntax, style)
    };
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
            if let Some(tests) = &mut facts.tests {
                tests.extend(parsed.tests);
            }
            Ok(())
        },
    )?;
    hooks.resolve(cx, files, &mut facts)?;
    Ok(facts)
}

/// The files as they are on disk, by their paths. The C and C++ frontends parse a text in
/// which spaces stand for macros, among them the name of a test and the tag that skips it.
/// Every other byte stays where it is, so a tree of that text fits the original one.
fn originals(cx: &ExtractContext) -> HashMap<&Path, &SourceFile> {
    let files = cx.files.iter();
    files
        .map(|file| (file.relative_path.as_path(), file))
        .collect()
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

/// Like `for_each_parsed`, for a second pass in which files do not depend on each
/// other. It `read`s them on all cores and visits what they yield in file order. A
/// tree is gone once its file is read.
pub fn for_each_read<T: Send>(
    files: &[SourceFile],
    language: &Language,
    read: impl Fn(&SourceFile, &Tree) -> T + Sync,
    mut visit: impl FnMut(T),
) {
    let done: Result<(), FrontendError> = in_batches(
        files,
        |_| language.clone(),
        |file, tree| tree.ok().map(|tree| read(file, &tree)),
        |_, item| {
            item.into_iter().for_each(&mut visit);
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
    tests: Vec<TestFact>,
}

impl ParsedFile {
    fn new(
        file: &SourceFile,
        original: &SourceFile,
        tree: Result<Tree, ParseFailure>,
        syntax: Option<&FunctionSyntax>,
        style: Option<TestStyle>,
    ) -> Self {
        match tree {
            Ok(tree) => Self {
                diagnostics: collect_error_diagnostics(file, &tree),
                functions: syntax
                    .map(|syntax| extract_functions(file, &tree, syntax))
                    .unwrap_or_default(),
                tests: syntax
                    .zip(style)
                    .map(|(syntax, style)| extract_tests(original, &tree, syntax, style))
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
                tests: Vec::new(),
            },
        }
    }
}

fn batches(files: &[SourceFile]) -> impl Iterator<Item = &[SourceFile]> {
    let mut rest = files;
    std::iter::from_fn(move || {
        let mut bytes = 0;
        let fits = |file: &&SourceFile| {
            bytes += file.contents.len();
            bytes <= BATCH_BYTES
        };
        // A file that is too large on its own still needs a batch.
        let count = rest.iter().take(BATCH_FILES).take_while(fits).count();
        let (batch, after) = rest.split_at(count.max(1).min(rest.len()));
        rest = after;
        (!batch.is_empty()).then_some(batch)
    })
}

/// Parse and `read` files on all cores, then `collect` them in file order, so
/// the result is the same on every run.
fn in_batches<T: Send>(
    files: &[SourceFile],
    language: impl Fn(&SourceFile) -> Language,
    read: impl Fn(&SourceFile, Result<Tree, ParseFailure>) -> T + Sync,
    mut collect: impl FnMut(&SourceFile, T) -> Result<(), FrontendError>,
) -> Result<(), FrontendError> {
    for batch in batches(files) {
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

#[cfg(test)]
mod tests {
    use super::{batches, for_each_read, BATCH_BYTES, BATCH_FILES};
    use archmonitor_plugin_api::{LanguageId, SourceFile};

    fn sizes(files: &[usize]) -> Vec<usize> {
        let files: Vec<SourceFile> = files
            .iter()
            .map(|bytes| SourceFile {
                path: "a".into(),
                relative_path: "a".into(),
                language: LanguageId::java(),
                contents: " ".repeat(*bytes),
            })
            .collect();
        batches(&files).map(<[SourceFile]>::len).collect()
    }

    #[test]
    fn batches_are_limited_by_files_and_by_bytes() {
        assert_eq!(sizes(&[]), [0; 0]);
        assert_eq!(sizes(&vec![1; BATCH_FILES + 1]), [BATCH_FILES, 1]);
        let half = BATCH_BYTES / 2;
        assert_eq!(sizes(&[half, half, 1, BATCH_BYTES + 1, 1]), [2, 1, 1, 1]);
    }

    #[test]
    fn files_that_are_read_on_all_cores_are_visited_in_order() {
        let files: Vec<SourceFile> = (0..BATCH_FILES + 10)
            .map(|index| SourceFile {
                path: "a".into(),
                relative_path: "a".into(),
                language: LanguageId::rust(),
                contents: format!("static A: u32 = {index};"),
            })
            .collect();
        let language = tree_sitter_rust::LANGUAGE.into();
        let read = |file: &SourceFile, tree: &tree_sitter::Tree| {
            assert!(!tree.root_node().has_error());
            file.contents.clone()
        };
        let mut visited = Vec::new();
        for_each_read(&files, &language, read, |contents| visited.push(contents));
        let expected: Vec<String> = files.into_iter().map(|file| file.contents).collect();
        assert_eq!(visited, expected);
    }
}
