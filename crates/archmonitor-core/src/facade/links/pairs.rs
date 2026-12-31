//! Match individual questions, never the symbol numbers or unrelated occurrences.
use super::{Decisions, Key, Kind};
use crate::facade::{view::Attempt, Pipeline};
use archmonitor_plugin_api::Site;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub(in crate::facade) struct PairPlan<'a> {
    renames: &'a HashMap<PathBuf, PathBuf>,
}

type Questions = HashMap<Key, bool>;

impl<'a> PairPlan<'a> {
    pub(in crate::facade) fn new(renames: &'a HashMap<PathBuf, PathBuf>) -> Self {
        Self { renames }
    }

    pub(in crate::facade) fn align(
        &self,
        views: &[Pipeline; 2],
        attempts: &mut [Attempt; 2],
    ) -> [bool; 2] {
        let [a, b] = attempts.each_ref().map(|a| a.decisions.questions());
        let mut gaps: [HashSet<Key>; 2] = Default::default();
        let old = groups(&views[0], &a, self.renames);
        let no_moves = HashMap::new();
        let new = groups(&views[1], &b, &no_moves);
        for (name, left) in old {
            let Some(right) = new.get(&name) else {
                continue;
            };
            match_sites(&left, right, &mut gaps);
        }
        if !views[0].graph.tests.is_empty() || !views[1].graph.tests.is_empty() {
            let policies = crate::PolicyIndex::new(views[1].config.clone());
            let missing = crate::rules::unpaired_calls(
                &views[0].graph,
                &views[1].graph,
                self.renames,
                &policies,
            );
            for (target, sites) in gaps.iter_mut().zip(missing) {
                target.extend(sites.into_iter().map(|site| Key {
                    origin: site.clone(),
                    site,
                    kind: Kind::Test,
                    question: archmonitor_plugin_api::LinkQuestion::Definition,
                }));
            }
        }
        let [left, right] = gaps;
        [
            attempts[0].decisions.disable(left),
            attempts[1].decisions.disable(right),
        ]
    }
}

// The source language determines which occurrences can affect a result. Keep
// the untrimmed byte range for lookup and use relative columns for pairing.
type Group<'a> = (
    &'a std::path::Path,
    Kind,
    archmonitor_plugin_api::LinkQuestion,
    &'a str,
);

struct Entry<'a> {
    key: &'a Key,
    line: &'a str,
    column: usize,
    good: bool,
}

fn groups<'a>(
    view: &'a Pipeline,
    queries: &'a Questions,
    renames: &'a HashMap<PathBuf, PathBuf>,
) -> HashMap<Group<'a>, Vec<Entry<'a>>> {
    let files: HashMap<_, _> = view
        .files
        .iter()
        .map(|f| (&f.relative_path, &f.contents))
        .collect();
    let mut groups = HashMap::<_, Vec<_>>::new();
    for (key, good) in queries {
        if key.kind == Kind::Test {
            continue;
        }
        let site = &key.site;
        let Some(text) = files.get(&site.file) else {
            continue;
        };
        let Some(word) = text.get(site.bytes.clone()) else {
            continue;
        };
        let file = renames.get(&site.file).unwrap_or(&site.file);
        let id = (file.as_path(), key.kind, key.question, word);
        let before = text[..site.bytes.start].rsplit('\n').next().unwrap_or("");
        let rest = text[site.bytes.start..].split('\n').next().unwrap_or("");
        let start = site.bytes.start - before.len();
        let line = text[start..site.bytes.start + rest.len()].trim();
        groups.entry(id).or_default().push(Entry {
            key,
            line,
            column: before.trim_start().len(),
            good: *good,
        });
    }
    for sites in groups.values_mut() {
        sites.sort_by_key(|s| s.key.site.bytes.start);
    }
    groups
}

fn match_sites(left: &[Entry<'_>], right: &[Entry<'_>], gaps: &mut [HashSet<Key>; 2]) {
    let mut by_line: HashMap<_, std::collections::VecDeque<_>> = HashMap::new();
    for (i, entry) in right.iter().enumerate() {
        by_line
            .entry((entry.line, entry.column))
            .or_default()
            .push_back(i);
    }
    let mut used = HashSet::new();
    let mut unmatched = Vec::new();
    for a in left {
        let found = by_line
            .get_mut(&(a.line, a.column))
            .and_then(|v| v.pop_front());
        if let Some(i) = found {
            compare(a, &right[i], gaps);
            used.insert(i);
        } else {
            unmatched.push(a);
        }
    }
    // A changed declaration can legitimately stop implementing a library method.
    if left.first().is_some_and(|e| {
        e.key.kind == Kind::Usage
            && e.key.question == archmonitor_plugin_api::LinkQuestion::Implementations
    }) {
        return;
    }
    let remaining = right
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .map(|(_, v)| v)
        .collect::<Vec<_>>();
    if let ([a], [b]) = (&unmatched[..], &remaining[..]) {
        compare(a, b, gaps);
    } else if !unmatched.is_empty() && !remaining.is_empty() {
        // Repeated, edited occurrences are not uniquely aligned.
        if unmatched.iter().chain(&remaining).any(|e| !e.good) {
            for (side, entries) in [unmatched, remaining].into_iter().enumerate() {
                gaps[side].extend(
                    entries
                        .into_iter()
                        .filter(|e| e.good)
                        .map(|e| e.key.clone()),
                );
            }
        }
    }
}

fn compare(a: &Entry<'_>, b: &Entry<'_>, gaps: &mut [HashSet<Key>; 2]) {
    if a.good != b.good {
        gaps[0].insert(a.key.clone());
        gaps[1].insert(b.key.clone());
    }
}

impl Decisions {
    fn questions(&self) -> Questions {
        self.queries
            .lock()
            .unwrap()
            .iter()
            .map(|(k, d)| (k.clone(), d.reason.is_none()))
            .collect()
    }

    fn disable(&mut self, gaps: HashSet<Key>) -> bool {
        let n = self.blocked.len();
        self.blocked.extend(gaps);
        if n == self.blocked.len() {
            return false;
        }
        self.queries.get_mut().unwrap().clear();
        self.aliases.get_mut().unwrap().clear();
        self.type_only.get_mut().unwrap().clear();
        true
    }

    pub(in crate::facade) fn masked_uses(&self) -> impl Iterator<Item = &Site> {
        self.blocked
            .iter()
            .filter(|k| {
                matches!(k.kind, Kind::Usage | Kind::Alias)
                    && k.question != archmonitor_plugin_api::LinkQuestion::Implementations
            })
            .map(|k| &k.site)
    }
}
