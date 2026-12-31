//! What the frontends say about declarations and uses.

use archmonitor_plugin_api::{
    LanguageFrontend, LanguageId, NameUse, SourceFile, SourceLinks, UsageFacts, UseTarget,
};
use rayon::prelude::*;
use std::collections::BTreeSet;

/// The facts of all languages in one, and the languages that have none. Each word in the
/// files of those may be a use.
pub(super) fn read(
    files: &[SourceFile],
    frontends: &[Box<dyn LanguageFrontend>],
    links: Option<&dyn SourceLinks>,
) -> (UsageFacts, BTreeSet<LanguageId>) {
    let mut without: BTreeSet<LanguageId> = files.iter().map(|it| it.language.clone()).collect();
    let present = frontends.iter().filter(|it| without.contains(&it.id()));
    let read: Vec<_> = present
        .collect::<Vec<_>>()
        .into_par_iter()
        .filter_map(|frontend| {
            let facts = match links {
                Some(index) => frontend.usage_with_links(files, index),
                None => frontend.usage(files),
            };
            Some((frontend.id(), facts?))
        })
        .collect();
    let mut all = UsageFacts::default();
    for (language, facts) in read {
        without.remove(&language);
        append(&mut all, facts);
    }
    let others = files.par_iter().enumerate();
    let others = others.filter(|(_, file)| without.contains(&file.language));
    let words: Vec<_> = others
        .map(|(index, file)| (index, words(&file.contents)))
        .collect();
    all.uses.extend(words);
    (all, without)
}

/// The numbers of declarations in `facts` start at 0, so they move behind those of `all`.
fn append(all: &mut UsageFacts, mut facts: UsageFacts) {
    let known = all.declarations.len();
    for declaration in &mut facts.declarations {
        declaration
            .overrides
            .iter_mut()
            .for_each(|index| *index += known);
    }
    for (_, uses) in &mut facts.uses {
        for name in uses {
            if let UseTarget::Declarations(found) = &mut name.target {
                found.iter_mut().for_each(|index| *index += known as u32);
            }
        }
    }
    all.declarations.append(&mut facts.declarations);
    all.uses.append(&mut facts.uses);
}

fn words(source: &str) -> Vec<NameUse> {
    let is_word = |ch: char| ch.is_alphanumeric() || "_$".contains(ch);
    let words = source
        .split(|ch| !is_word(ch))
        .filter(|word| !word.is_empty());
    let words = words.map(|word| NameUse {
        start: (word.as_ptr() as usize - source.as_ptr() as usize) as u32,
        length: word.len() as u32,
        arguments: None,
        target: UseTarget::Unknown,
    });
    words.collect()
}
