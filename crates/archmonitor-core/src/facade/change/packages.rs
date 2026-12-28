//! Packages that have another name after a change, because their files moved or name them
//! in another way.

use crate::facade::Checked;
use crate::graph::{ArchGraph, GraphPackage};
use crate::report::Finding;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

type Renames = HashMap<PathBuf, PathBuf>;
/// How many files of a package are in each package of the new code.
type Votes<'a> = BTreeMap<&'a PackageId, BTreeMap<&'a PackageId, usize>>;

/// How the new code names what the old code has.
#[derive(Default)]
pub(in crate::facade) struct PackageNames {
    /// The new name of each package that has another one.
    names: BTreeMap<String, String>,
    /// Those of them that a package still has. A part of its files moved.
    kept: BTreeSet<String>,
    /// How a file, by its new path, imports a package that has another name now.
    imports: BTreeMap<PathBuf, BTreeMap<String, String>>,
}

impl PackageNames {
    pub(super) fn between(before: &ArchGraph, after: &ArchGraph, renames: &Renames) -> Self {
        let votes = add_parents(votes(before, after, renames), before, after);
        let mut found = Self::default();
        let mut moved: BTreeMap<&PackageId, &PackageId> = BTreeMap::new();
        for (old, places) in votes {
            let Some(new) = place_of_most(&places).filter(|new| *new != old) else {
                continue;
            };
            let (Some(from), Some(to)) = (before.packages.get(old), after.packages.get(new)) else {
                continue;
            };
            moved.insert(old, new);
            if from.name != to.name {
                found.names.insert(from.name.clone(), to.name.clone());
            }
        }
        let now = after.packages.values().map(|package| &package.name);
        let is_kept = |name: &&String| found.names.contains_key(*name);
        found.kept = now.filter(is_kept).cloned().collect();
        if !moved.is_empty() {
            found.find_imports(before, after, renames, &moved);
        }
        found
    }

    /// Pair the imports of each file that lead to the same package and are worded in
    /// another way now.
    fn find_imports(
        &mut self,
        before: &ArchGraph,
        after: &ArchGraph,
        renames: &Renames,
        moved: &BTreeMap<&PackageId, &PackageId>,
    ) {
        let mut old: BTreeMap<(&Path, &PackageId), Vec<&str>> = BTreeMap::new();
        for edge in &before.edges {
            if let Some(to) = moved.get(&edge.to_package) {
                let targets = old.entry((new_path(&edge.from_file, renames), *to));
                targets.or_default().push(&edge.raw_target);
            }
        }
        let mut new: BTreeMap<(&Path, &PackageId), Vec<&str>> = BTreeMap::new();
        for edge in &after.edges {
            let key = (edge.from_file.as_path(), &edge.to_package);
            if old.contains_key(&key) {
                new.entry(key).or_default().push(&edge.raw_target);
            }
        }
        for (key, targets) in old {
            let now = new.remove(&key).unwrap_or_default();
            let gone = only_in(&targets, &now);
            let added = only_in(&now, &targets);
            if gone.len() != added.len() {
                continue;
            }
            let pairs = gone.into_iter().zip(added);
            let pairs = pairs.map(|(old, new)| (old.to_string(), new.to_string()));
            self.imports
                .entry(key.0.to_path_buf())
                .or_default()
                .extend(pairs);
        }
    }

    /// Let the findings about the old code name the packages as the new code does.
    pub(super) fn follow(&self, checked: &mut Checked) {
        if self.names.is_empty() && self.imports.is_empty() {
            return;
        }
        self.rename_in(&mut checked.report.findings, |it| it);
        self.rename_in(&mut checked.accepted, |(finding, _)| finding);
    }

    pub(in crate::facade) fn rename_in<T: Clone>(
        &self,
        items: &mut Vec<T>,
        finding_of: impl Fn(&mut T) -> &mut Finding,
    ) {
        let mut stayed = Vec::new();
        for item in items.iter_mut() {
            let original = item.clone();
            if self.rename(finding_of(item)) {
                stayed.push(original);
            }
        }
        items.extend(stayed);
    }

    /// Returns whether the finding can also be about a part that did not move.
    fn rename(&self, finding: &mut Finding) -> bool {
        let imports = finding.file.as_ref().and_then(|it| self.imports.get(it));
        let own = finding.package.clone();
        let own = own.filter(|_| finding.rule_id == "no_unused_code");
        let mut has_part_left = false;
        let mut name = |word: &str| -> Option<String> {
            if let Some(new) = self.names.get(word) {
                has_part_left |= self.kept.contains(word);
                return Some(new.clone());
            }
            // `shop.Cart.total()` in the package `shop`.
            let member = own
                .as_deref()
                .and_then(|own| Some((own, word.strip_prefix(own)?)));
            let member = member.filter(|(_, rest)| rest.starts_with(['.', ':']));
            if let Some((new, rest)) = member.and_then(|(own, it)| Some((self.names.get(own)?, it)))
            {
                has_part_left |= own.as_ref().is_some_and(|own| self.kept.contains(own));
                return Some(format!("{new}{rest}"));
            }
            let import = imports.and_then(|imports| imports.get(word));
            import.cloned().or_else(|| self.name_of_pattern(word))
        };
        finding.message = replace_words(&finding.message, &mut name);
        if let Some(new) = finding.package.as_deref().and_then(&mut name) {
            finding.package = Some(new);
        }
        for dependency in &mut finding.dependencies {
            let ends = dependency.split(" -> ");
            let ends = ends.map(|end| name(end).unwrap_or_else(|| end.to_string()));
            *dependency = ends.collect::<Vec<_>>().join(" -> ");
        }
        finding.dependencies.sort();
        has_part_left
    }

    /// `app/storage/**` for `app/db/**`. A message can name the setting that it is about.
    fn name_of_pattern(&self, pattern: &str) -> Option<String> {
        let start = pattern.find(['*', '?', '[', '{'])?;
        let name = pattern[..start].trim_end_matches(['/', '.', ':']);
        let new = self.names.get(name)?;
        Some(format!("{new}{}", &pattern[name.len()..]))
    }
}

fn votes<'a>(before: &'a ArchGraph, after: &'a ArchGraph, renames: &Renames) -> Votes<'a> {
    let mut new: HashMap<&Path, Vec<&GraphPackage>> = HashMap::new();
    for package in after.packages.values() {
        for file in &package.files {
            new.entry(file).or_default().push(package);
        }
    }
    let mut old: HashMap<&Path, Vec<&GraphPackage>> = HashMap::new();
    for package in before.packages.values() {
        for file in &package.files {
            old.entry(file).or_default().push(package);
        }
    }
    let mut votes = Votes::new();
    for (file, old) in old {
        let Some(new) = new.get(new_path(file, renames)) else {
            continue;
        };
        // A file can have several packages, such as the namespaces of C#.
        let gone = old
            .iter()
            .filter(|it| !new.iter().any(|new| new.id == it.id));
        let added = new
            .iter()
            .filter(|it| !old.iter().any(|old| old.id == it.id));
        let (gone, added): (Vec<_>, Vec<_>) = (gone.collect(), added.collect());
        let is_paired = gone.len() == added.len();
        let pairs = gone.into_iter().zip(added).filter(|_| is_paired);
        for (from, to) in pairs {
            let places = votes.entry(&from.id).or_default();
            *places.entry(&to.id).or_default() += 1;
        }
        for same in old
            .iter()
            .filter(|it| new.iter().any(|new| new.id == it.id))
        {
            let places = votes.entry(&same.id).or_default();
            *places.entry(&same.id).or_default() += 1;
        }
    }
    votes
}

/// The package that has more than half of the files. A package that is split evenly has not
/// moved: its findings would hide those of a new package.
fn place_of_most<'a>(places: &BTreeMap<&'a PackageId, usize>) -> Option<&'a PackageId> {
    let all: usize = places.values().sum();
    let mut places = places.iter();
    places
        .find(|(_, files)| **files * 2 > all)
        .map(|(new, _)| *new)
}

/// A package without files of its own goes by the packages in it.
fn add_parents<'a>(mut votes: Votes<'a>, before: &'a ArchGraph, after: &'a ArchGraph) -> Votes<'a> {
    let mut open: Vec<(&PackageId, &PackageId)> = Vec::new();
    for (old, places) in &votes {
        open.extend(place_of_most(places).map(|new| (*old, new)));
    }
    while let Some((old, new)) = open.pop() {
        let parent = |graph: &'a ArchGraph, id: &PackageId| graph.packages.get(id)?.parent.as_ref();
        let (Some(old), Some(new)) = (parent(before, old), parent(after, new)) else {
            continue;
        };
        let has_files = |it: &GraphPackage| !it.files.is_empty();
        if before.packages.get(old).is_some_and(has_files) {
            continue;
        }
        let places = votes.entry(old).or_default();
        if !places.contains_key(new) {
            open.push((old, new));
        }
        *places.entry(new).or_default() += 1;
    }
    votes
}

fn new_path<'a>(file: &'a Path, renames: &'a Renames) -> &'a Path {
    renames.get(file).map_or(file, PathBuf::as_path)
}

fn only_in<'a>(targets: &[&'a str], others: &[&str]) -> Vec<&'a str> {
    let targets = targets.iter().filter(|target| !others.contains(target));
    let mut seen = BTreeSet::new();
    targets.copied().filter(|it| seen.insert(*it)).collect()
}

/// Replace the words of a message that have a `name`. A word can be in brackets, and a
/// mark can follow it.
fn replace_words(message: &str, name: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let words = message.split(' ').map(|full| {
        let start = full.len() - full.trim_start_matches('(').len();
        let mut end = full.len();
        while start < end {
            if let Some(new) = name(&full[start..end]) {
                return format!("{}{new}{}", &full[..start], &full[end..]);
            }
            let Some(shorter) = full[..end].strip_suffix(['.', ',', ';', ':', ')']) else {
                break;
            };
            end = shorter.len();
        }
        full.to_string()
    });
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::replace_words;

    #[test]
    fn only_whole_names_are_replaced() {
        let mut name = |word: &str| (word == "a.b").then(|| "c".to_string());
        let message = "package a.b: a.b.c, a.b (x.py -> a.b) and xa.b; a.b.";
        let expected = "package c: a.b.c, c (x.py -> c) and xa.b; c.";
        assert_eq!(replace_words(message, &mut name), expected);
    }
}
