//! The text that the C and C++ frontends give to tree-sitter.
//!
//! Macros are not expanded, and the grammars cannot read every place where one
//! stands. Such text is blanked out before a file is parsed. Every line and
//! column stays where it is, so what a tree says about the blanked text holds
//! for the file.

use super::initializer_conditionals::without_initializer_conditionals;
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
    let blanked: Vec<Option<String>> = files
        .par_iter()
        .map(|file| blanked(&file.contents, language))
        .collect();
    if blanked.iter().all(Option::is_none) {
        return Cow::Borrowed(files);
    }
    let files = files.iter().zip(blanked).map(|(file, contents)| {
        let mut file = file.clone();
        if let Some(contents) = contents {
            file.contents = contents;
        }
        file
    });
    Cow::Owned(files.collect())
}

/// `None` if nothing in the text is blanked out. The search for type macros
/// parses the text, so the conditional lines go first.
fn blanked(text: &str, language: &Language) -> Option<String> {
    let text = without_initializer_conditionals(text);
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
