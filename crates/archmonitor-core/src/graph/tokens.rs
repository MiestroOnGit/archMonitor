//! The tokens of the files, in a form that is cheap to compare.

use super::ArchGraph;
use archmonitor_plugin_api::{LanguageFrontend, LanguageId, SourceFile, SourceToken, TokenKind};
use rayon::prelude::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub(crate) struct FileTokens {
    pub(crate) path: PathBuf,
    pub(crate) language: LanguageId,
    pub(crate) tokens: Vec<Token>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    /// Stands for the text. A project has far too few words for two of them to share
    /// one of the 2^64 values.
    pub(crate) text: u64,
    pub(crate) line: u32,
    pub(crate) kind: TokenKind,
    pub(crate) in_test: bool,
}

/// Read the tokens of all files. Returns the languages that have none.
pub(crate) fn attach_tokens(
    graph: &mut ArchGraph,
    files: &[SourceFile],
    frontends: &[Box<dyn LanguageFrontend>],
) -> BTreeSet<LanguageId> {
    let read = |file: &SourceFile| {
        let frontend = frontends.iter().find(|item| item.id() == file.language);
        let tokens = frontend.and_then(|frontend| frontend.tokens(file));
        let tokens = tokens.ok_or_else(|| file.language.clone())?;
        Ok(FileTokens {
            path: file.relative_path.clone(),
            language: file.language.clone(),
            tokens: tokens.iter().map(token).collect(),
        })
    };
    let read: Vec<Result<FileTokens, LanguageId>> = files.par_iter().map(read).collect();
    let mut without = BTreeSet::new();
    for file in read {
        match file {
            Ok(tokens) => graph.tokens.push(tokens),
            Err(language) => {
                without.insert(language);
            }
        }
    }
    without
}

fn token(token: &SourceToken) -> Token {
    let mut hasher = DefaultHasher::new();
    token.text.hash(&mut hasher);
    Token {
        text: hasher.finish(),
        line: token.line,
        kind: token.kind,
        in_test: token.in_test,
    }
}
