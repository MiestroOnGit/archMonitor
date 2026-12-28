//! Names that no syntax tree of a file shows: those that a macro puts together or gives a
//! receiver, those in an included file that the frontends do not read, and those of classes
//! with a macro in front of the name.

use super::macros::{class_heads, words, Macros, Names};
use archmonitor_plugin_api::SourceFile;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The files that the C and C++ frontends read.
const READ: &[&str] = &["c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx"];

/// Which of `names` stand in such a place.
pub(super) fn names_elsewhere(files: &[SourceFile], names: &HashSet<&str>) -> HashSet<String> {
    // C and C++ share their headers.
    let is_ours = |file: &&SourceFile| matches!(file.language.as_str(), "c" | "cpp");
    let files: Vec<&SourceFile> = files.iter().filter(is_ours).collect();
    let included = included_texts(&files);
    let own = files.iter().map(|file| file.contents.as_str());
    let texts: Vec<&str> = own.chain(included.iter().map(String::as_str)).collect();

    let macros = texts.par_iter().fold(Macros::default, |mut macros, text| {
        macros.add(text);
        macros
    });
    let macros = macros.reduce(Macros::default, Macros::extend);
    let (by_word, mut found) = macros.joined(&Names::new(names));
    // What comes from an argument must be a word somewhere.
    let present = texts.par_iter().flat_map_iter(|text| words(text));
    let present: HashSet<&str> = present.filter(|word| by_word.contains_key(word)).collect();
    found.extend(present.iter().flat_map(|word| &by_word[word]));

    let called = texts.par_iter();
    let called = called.flat_map_iter(|text| macros.names_with_receiver(text));
    let called = called.chain(included.par_iter().flat_map_iter(|text| words(text)));
    let called = called.chain(texts.par_iter().flat_map_iter(|text| class_heads(text)));
    let called: HashSet<&str> = called.filter(|name| names.contains(name)).collect();
    let found = found.into_iter().chain(called);
    found.map(str::to_string).collect()
}

/// The text of the files that others include and no frontend reads, such as `table.inc`.
fn included_texts(files: &[&SourceFile]) -> Vec<String> {
    let mut waiting: Vec<(PathBuf, &Path)> = Vec::new();
    for file in files {
        let depth = file.relative_path.components().count();
        let root = file.path.ancestors().nth(depth);
        let found = includes(&file.contents, &file.path, root.unwrap_or(&file.path));
        waiting.extend(
            found
                .into_iter()
                .map(|path| (path, root.unwrap_or(&file.path))),
        );
    }
    let mut seen = HashSet::new();
    let mut texts = Vec::new();
    while let Some((path, root)) = waiting.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let found = includes(&text, &path, root);
        waiting.extend(found.into_iter().map(|path| (path, root)));
        texts.push(text);
    }
    texts
}

/// The files with another ending that this one includes, from the nearest directory above it
/// that has them.
fn includes(source: &str, file: &Path, root: &Path) -> Vec<PathBuf> {
    let directives = source
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix('#'));
    let paths = directives.filter_map(|directive| {
        let path = directive.trim_start().strip_prefix("include")?.trim_start();
        let path = path.strip_prefix(['"', '<'])?;
        let path = Path::new(path.split(['"', '>']).next()?);
        let ending = path.extension()?.to_str()?;
        (!READ.contains(&ending)).then_some(path)
    });
    let found = paths.filter_map(|path| {
        let above = file.ancestors().skip(1);
        let mut above = above.take_while(|directory| directory.starts_with(root));
        above.find_map(|directory| {
            let path = directory.join(path);
            path.is_file().then_some(path)
        })
    });
    found.collect()
}
