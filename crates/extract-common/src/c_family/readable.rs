//! The text that the C and C++ frontends give to tree-sitter.
//!
//! Macros are not expanded, and the grammars cannot read every place where one
//! stands. Such text is blanked out before a file is parsed. Every line and
//! column stays where it is, so what a tree says about the blanked text holds
//! for the file.

use super::initializer_conditionals::without_initializer_conditionals;
use super::macros::without_macros;
use super::test_names::{TestName, TestNames};
use super::type_macros::blank_type_macros;
use crate::comments::comments_from_tree;
use crate::metrics::metrics_from_tree;
use crate::tokens::tokens_in;
use crate::ts::parse_source;
use archmonitor_plugin_api::{FileMetrics, SourceComment, SourceFile, SourceToken};
use rayon::prelude::*;
use std::borrow::Cow;
use tree_sitter::Language;

/// The files for `extract`, without the conditional lines in their initializers
/// and without the macros in the heads of their types.
pub fn readable<'a>(files: &'a [SourceFile], language: &Language) -> Cow<'a, [SourceFile]> {
    let blanked = files
        .par_iter()
        .map(|file| readable_text(&file.contents, language))
        .collect();
    with_contents(files, blanked)
}

/// Like `readable`, for C++: also without the macros that stand in place of a
/// declaration or a statement, such as `Q_OBJECT`. Returns the names of the tests that
/// macros declare, too.
pub fn readable_cpp<'a>(
    files: &'a [SourceFile],
    language: &Language,
) -> (Cow<'a, [SourceFile]>, TestNames) {
    let read = files.par_iter();
    let read = read.map(|file| readable_cpp_text(&file.contents, language));
    let read: Vec<_> = read.collect();
    let (blanked, tests): (Vec<_>, Vec<_>) = read.into_iter().unzip();
    let paths = files.iter().map(|file| file.relative_path.clone());
    let tests = paths.zip(tests).filter(|(_, tests)| !tests.is_empty());
    (with_contents(files, blanked), TestNames(tests.collect()))
}

/// The text for tree-sitter, or `None` if it is the same.
pub(super) fn readable_text(text: &str, language: &Language) -> Option<String> {
    blanked(without_initializer_conditionals(text), language)
}

/// Like `readable_text`, for C++, with the tests that macros declare.
pub(super) fn readable_cpp_text(
    text: &str,
    language: &Language,
) -> (Option<String>, Vec<TestName>) {
    let text = without_initializer_conditionals(text);
    let (without, tests) = without_macros(&text);
    let text = without.map_or(text, Cow::Owned);
    (blanked(text, language), tests)
}

/// The files with these contents, where `None` keeps those of the file.
fn with_contents(files: &[SourceFile], contents: Vec<Option<String>>) -> Cow<'_, [SourceFile]> {
    if contents.iter().all(Option::is_none) {
        return Cow::Borrowed(files);
    }
    let files = files.iter().zip(contents).map(|(file, contents)| {
        let mut file = file.clone();
        if let Some(contents) = contents {
            file.contents = contents;
        }
        file
    });
    Cow::Owned(files.collect())
}

/// Blank the macros in the heads of types. `None` if the text is the one of the file.
/// The search for them parses the text, so it comes last.
fn blanked(text: Cow<'_, str>, language: &Language) -> Option<String> {
    let without_macros = blank_type_macros(&text, language);
    without_macros.or(match text {
        Cow::Owned(text) => Some(text),
        Cow::Borrowed(_) => None,
    })
}

/// Line counts of a file. A blanked line is code, as the line in the file is.
pub fn file_metrics(language: Language, source: &str) -> FileMetrics {
    match parse_source(language, &without_initializer_conditionals(source)) {
        Ok(tree) => metrics_from_tree(source, &tree),
        Err(_) => FileMetrics::physical(source),
    }
}

/// Every comment of a file, in source order. A comment behind a blanked
/// `#endif` is beside code, as it is in the file.
pub fn comments(language: Language, source: &str) -> Vec<SourceComment> {
    let tree = parse_source(language, &without_initializer_conditionals(source));
    tree.map_or_else(|_| Vec::new(), |tree| comments_from_tree(source, &tree))
}

/// The code of a file, without the conditional lines in its initializers.
pub fn tokens(language: Language, source: &str) -> Vec<SourceToken> {
    tokens_in(language, &without_initializer_conditionals(source))
}
