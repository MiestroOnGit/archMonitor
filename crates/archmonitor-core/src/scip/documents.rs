//! The documents of SCIP indexes as places in the files of the project.

use crate::scip::{Occurrence, Scip};
use crate::scope::path_inside;
use archmonitor_plugin_api::{slash_path, SourceFile};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A name that an index knows, at a byte of a file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(super) document: usize,
    pub(super) roles: u32,
    pub(super) unique_root: bool,
    pub(crate) symbol: usize,
    pub(crate) is_definition: bool,
    /// Whether the name of the symbol stands there. Otherwise the file is not the one that
    /// the index is about, or the code uses the symbol without its name.
    pub(crate) has_name: bool,
    conflicts: bool,
}

#[derive(Default)]
pub(super) struct Matched {
    /// Even an empty document makes two snapshots overlap.
    pub(super) owners: HashMap<usize, Vec<usize>>,
    pub(super) places: HashMap<usize, Vec<Place>>,
    pub(super) stale_files: HashSet<usize>,
    pub(super) stale_indexes: HashSet<usize>,
}

/// The places in each file, by the index of the file, in order.
pub(super) fn places(
    scip: &Scip,
    root: &Path,
    files: &[SourceFile],
    is_indexed: impl Fn(&SourceFile) -> bool,
) -> Matched {
    if scip.documents.is_empty() {
        return Matched::default();
    }
    let by_path: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (slash_path(&file.relative_path), index))
        .collect();
    let in_snapshot = |path: &str| match &scip.verified {
        Some(paths) => paths.contains(path),
        None => by_path.contains_key(path),
    };
    let mut matched = Matched::default();
    for (index, indexed_root) in scip.roots.iter().enumerate() {
        let documents = scip
            .documents
            .iter()
            .enumerate()
            .filter(|(_, it)| it.index == index);
        let documents: Vec<_> = documents.collect();
        let paths = documents.iter().map(|(_, document)| document.path.as_str());
        let Some((way, unique)) = best_way(paths.collect(), indexed_root, root, in_snapshot) else {
            continue;
        };
        if !unique {
            continue;
        }
        for (id, document) in documents {
            let file = way
                .follow(&document.path)
                .filter(|path| in_snapshot(path))
                .and_then(|path| by_path.get(&path));
            let Some(file) = file.filter(|file| is_indexed(&files[**file])) else {
                continue;
            };
            matched.owners.entry(*file).or_default().push(index);
            let found = places_in(scip, id, unique, &files[*file].contents);
            if stale(scip, &found) {
                matched.stale_files.insert(*file);
                matched.stale_indexes.insert(index);
            } else {
                matched.places.entry(*file).or_default().extend(found);
            }
        }
    }
    for places in matched.places.values_mut() {
        places.sort_by_key(|place| place.start);
    }
    matched
}

/// Reject a conflicting name or position, or a file where most declarations moved.
/// Macro expansions can also put declarations at places without a name.
fn stale(scip: &Scip, places: &[Place]) -> bool {
    if places.iter().any(|place| place.conflicts) {
        return true;
    }
    // The symbol of a whole file stands at its start, without a name.
    let is_name = |place: &&Place| {
        let has_name = scip.symbols[place.symbol].last.is_some();
        has_name
            && place.is_definition
            && place.start > 0
            && scip.documents[place.document].text.is_empty()
    };
    let places: Vec<&Place> = places.iter().filter(is_name).collect();
    let named = places.iter().filter(|place| place.has_name).count();
    named * 2 < places.len()
}

/// How a path in an index becomes one in the project.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Way {
    /// The root is inside this checkout, so parent components have a known base.
    Local(String),
    /// The index is about this directory of the project.
    Below(String),
    /// The project is this directory of what the index is about.
    Above(String),
}

impl Way {
    fn follow(&self, path: &str) -> Option<String> {
        if path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') {
            return None;
        }
        match self {
            Way::Local(directory) => local_path(directory, path),
            Way::Below(directory) => Some(format!("{directory}{path}")),
            Way::Above(directory) => path.strip_prefix(directory).map(str::to_string),
        }
    }
}

// A build of one workspace can include ../other/src. Never follow a
// parent outside the checkout or resolve it relative to a guessed root.
fn local_path(directory: &str, path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in directory.split('/').chain(path.split('/')) {
        match part {
            "" | "." => continue,
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

/// The way that leads to most files. An index may be from another machine, so only the last
/// directories of its root say something.
fn best_way(
    paths: Vec<&str>,
    indexed_root: &str,
    root: &Path,
    in_snapshot: impl Fn(&str) -> bool,
) -> Option<(Way, bool)> {
    let below = endings(indexed_root).into_iter().map(Way::Below);
    let above = endings(&slash_path(root)).into_iter().map(Way::Above);
    // Two builds often have the same relative path, such as src/index.ts.
    // On this machine the full build root settles a tie.
    let exact = path_inside(Path::new(indexed_root), root).map(Way::Local);
    let ways = exact
        .clone()
        .into_iter()
        .chain([Way::Below(String::new())])
        .chain(below)
        .chain(above);
    let mut best = None;
    let mut most = 0;
    let mut unique = true;
    for way in ways {
        let found = paths.iter().filter_map(|path| way.follow(path));
        let count = found.filter(|path| in_snapshot(path)).count();
        if count > most {
            most = count;
            best = Some(way);
            unique = true;
        } else if count == most && best.as_ref() != Some(&way) && best != exact {
            unique = false;
        }
    }
    best.map(|way| (way, unique))
}

/// `shop/` and `code/shop/` of `/code/shop`.
fn endings(directory: &str) -> Vec<String> {
    let directory = directory.trim_matches('/');
    let starts = directory.match_indices('/').map(|(at, _)| at + 1);
    let starts = [0]
        .into_iter()
        .chain(starts)
        .filter(|_| !directory.is_empty());
    let mut endings: Vec<String> = starts.map(|at| directory[at..].to_string() + "/").collect();
    endings.reverse();
    endings
}

fn lines_of(contents: &str) -> Vec<(usize, &str)> {
    let mut start = 0;
    let lines = contents.split('\n').map(|line| {
        let found = (start, line.trim_end_matches('\r'));
        start += line.len() + 1;
        found
    });
    lines.collect()
}

fn places_in(scip: &Scip, id: usize, unique_root: bool, contents: &str) -> Vec<Place> {
    let document = &scip.documents[id];
    let lines = lines_of(contents);
    // Kotlin emits synthetic methods at a data class name. When the index
    // includes the source, compare it directly instead of guessing from names.
    let has_text = !document.text.is_empty();
    let text_changed = has_text && document.text != contents;
    // A place that is not in the file any more becomes the end of the line or of the file.
    let at = |occurrence: &Occurrence| {
        let line = lines.get(occurrence.line as usize);
        let line_missing = line.is_none();
        let (start, line) = line.copied().unwrap_or((contents.len(), ""));
        let column = document.encoding.byte_in(line, occurrence.column);
        (
            start,
            line,
            column.unwrap_or(line.len()),
            line_missing || column.is_none(),
        )
    };
    // An index has no names for local variables, so the code tells them.
    let definitions = document.occurrences.iter().filter(|it| it.is_definition());
    let names: HashSet<&str> = definitions
        .clone()
        .filter_map(|it| scip.symbols[it.symbol].last.as_ref())
        .map(|last| last.name.as_str())
        .collect();
    let locals = definitions.filter(|it| scip.symbols[it.symbol].last.is_none());
    let locals: HashMap<usize, &str> = locals
        .filter_map(|it| {
            let (_, line, column, _) = at(it);
            Some((it.symbol, word_at(line, column)?))
        })
        .collect();
    let places = document.occurrences.iter().map(|occurrence| {
        let (start, line, column, out_of_bounds) = at(occurrence);
        let last = scip.symbols[occurrence.symbol].last.as_ref();
        let name = last.map(|last| last.name.as_str());
        let name = name.or_else(|| locals.get(&occurrence.symbol).copied());
        let has_name = name.is_some_and(|name| is_word_at(line, column, name));
        // A name may be implicit, or imported under an alias. A different
        // local declaration at a reference or a renamed function is evidence
        // of a stale document even if every other declaration still matches.
        let changed = !has_text
            && !has_name
            && last.is_some_and(|last| {
                if !identifier(&last.name) {
                    return false;
                }
                let local = names.contains(last.name.as_str());
                let word = word_at(line, column);
                if occurrence.is_definition() {
                    last.is_method && word.is_some()
                } else {
                    local && word.is_some_and(|w| names.contains(w))
                }
            });
        let start = start + column;
        let (row, col) = occurrence.end;
        let end = lines
            .get(row as usize)
            .and_then(|(base, line)| document.encoding.byte_in(line, col).map(|end| base + end));
        Place {
            start,
            end: end.unwrap_or(start),
            document: id,
            unique_root,
            roles: occurrence.roles,
            conflicts: text_changed
                || out_of_bounds
                || changed
                || end.is_none_or(|end| end < start),
            symbol: occurrence.symbol,
            is_definition: occurrence.is_definition(),
            has_name,
        }
    });
    places.collect()
}

fn identifier(name: &str) -> bool {
    name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn word_at(line: &str, column: usize) -> Option<&str> {
    let rest = line.get(column..)?;
    let end = rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_'));
    let word = &rest[..end.unwrap_or(rest.len())];
    (!word.is_empty()).then_some(word)
}

fn is_word_at(line: &str, column: usize, name: &str) -> bool {
    let Some(after) = line.get(column..).and_then(|rest| rest.strip_prefix(name)) else {
        return false;
    };
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    !(after.starts_with(is_word) && name.ends_with(is_word))
}

#[cfg(test)]
mod tests {
    use super::{endings, is_word_at};

    #[test]
    fn a_parent_path_needs_a_known_root_and_must_stay_inside_it() {
        use super::Way;
        let local = Way::Local("client".into());
        assert_eq!(
            local.follow("../shared/./config.ts").as_deref(),
            Some("shared/config.ts")
        );
        assert_eq!(local.follow("../../outside.ts"), None);
        assert_eq!(local.follow("/src/config.ts"), None);
        assert_eq!(local.follow("C:/src/config.ts"), None);
    }

    #[test]
    fn a_name_must_stand_there_whole() {
        assert!(is_word_at("a.total()", 2, "total"));
        assert!(!is_word_at("a.totals()", 2, "total"));
        assert!(!is_word_at("a.total()", 20, "total"));
    }

    #[test]
    fn the_shortest_ending_comes_first() {
        assert_eq!(endings("/code/shop"), ["shop/", "code/shop/"]);
        assert!(endings("").is_empty());
    }
}
