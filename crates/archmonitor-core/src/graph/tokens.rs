//! The tokens of the files, in a form that is cheap to compare.

use super::ArchGraph;
use archmonitor_plugin_api::{LanguageFrontend, LanguageId, SourceFile, SourceToken, TokenKind};
use rayon::prelude::*;
use std::collections::BTreeSet;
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
    Token {
        text: text_hash(&token.text),
        line: token.line,
        kind: token.kind,
        in_test: token.in_test,
    }
}

/// The FNV-1a hash. A baseline keeps numbers that come from it, so they must be the same
/// in each version.
fn text_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}
