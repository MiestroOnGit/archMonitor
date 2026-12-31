//! Keep identity local to each revision. Raw offsets and SCIP symbols are never
//! compared across the change.
use super::{is_in_test, Test};
use crate::graph::{ArchGraph, GraphFunction};
use archmonitor_plugin_api::{LanguageId, Site, TestFact};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The tests in a graph remain in place until judgment. Two declarations
/// with the same file, line and name still have distinct addresses.
type Caller = *const TestFact;
type Key<'a> = (&'a LanguageId, &'a Path, Option<&'a str>, &'a str, &'a str);

/// Return the calls whose exact answers would give only one revision the
/// benefit of the index. This runs before strict and verbose reporting.
pub(crate) fn unpaired_calls(
    before: &ArchGraph,
    after: &ArchGraph,
    renames: &HashMap<PathBuf, PathBuf>,
    policies: &crate::PolicyIndex,
) -> [Vec<Site>; 2] {
    let old = crate::rules::test_files(before, policies);
    let new = crate::rules::test_files(after, policies);
    let (left, right) = Links::paired(before, after, renames, &old, &new);
    [left.gaps, right.gaps]
}

#[derive(Clone, Copy)]
pub(super) struct Call<'a> {
    pub index: usize,
    pub name: &'a str,
    pub helper: Option<Test<'a>>,
    pub remains: bool,
    pub assertion: Option<usize>,
    key: Key<'a>,
}

#[derive(Default)]
pub(super) struct Links<'a> {
    calls: HashMap<Caller, Vec<Call<'a>>>,
    signatures: HashMap<Caller, &'a str>,
    gaps: Vec<Site>,
}

impl<'a> Links<'a> {
    pub fn get(&self, test: &'a TestFact) -> &[Call<'a>] {
        self.calls
            .get(&std::ptr::from_ref(test))
            .map_or(&[], Vec::as_slice)
    }

    pub fn signature(&self, test: &TestFact) -> &'a str {
        self.signatures
            .get(&std::ptr::from_ref(test))
            .copied()
            .unwrap_or("")
    }

    pub fn paired(
        before: &'a ArchGraph,
        after: &'a ArchGraph,
        moved: &'a HashMap<PathBuf, PathBuf>,
        old_files: &HashSet<&Path>,
        new_files: &HashSet<&Path>,
    ) -> (Self, Self) {
        if !before
            .tests
            .values()
            .flatten()
            .chain(after.tests.values().flatten())
            .flat_map(|t| &t.call_sites)
            .any(|c| c.target.is_some())
        {
            return (Self::default(), Self::default());
        }
        let place = |file: &'a Path| moved.get(file).map_or(file, PathBuf::as_path);
        let old = Declarations::read(before, old_files, place);
        let new = Declarations::read(after, new_files, |file| file);
        let mut left = old.resolve(before, &new);
        let mut right = new.resolve(after, &new);

        let mut by_name: HashMap<_, Vec<_>> = HashMap::new();
        for (language, test) in all_tests(after) {
            by_name
                .entry((language, &test.name, test.is_test))
                .or_default()
                .push(test);
        }
        for (language, test) in all_tests(before) {
            let Some(peers) = by_name.get(&(language, &test.name, test.is_test)) else {
                continue;
            };
            let same = peers
                .iter()
                .copied()
                .filter(|other| other.file == place(&test.file) && other.scope == test.scope)
                .collect::<Vec<_>>();
            let peer = match same.as_slice() {
                [one] => Some(*one),
                [] if test.is_test && peers.len() == 1 => Some(peers[0]),
                _ => unique_signature(&same, &right, left.signature(test)),
            };
            if let Some(peer) = peer {
                left.balance(test, &mut right, peer);
            }
        }
        (left, right)
    }

    fn balance(&mut self, test: &'a TestFact, other: &mut Self, peer: &'a TestFact) {
        let (a, b) = (self.get(test), other.get(peer));
        if a.is_empty() && b.is_empty() {
            return;
        }
        let left = incomplete(test, a, peer, b);
        let right = incomplete(peer, b, test, a);
        self.decline(test, &left);
        other.decline(peer, &right);
    }

    fn decline(&mut self, test: &TestFact, lost: &HashSet<usize>) {
        if let Some(calls) = self.calls.get_mut(&std::ptr::from_ref(test)) {
            calls.retain(|call| !lost.contains(&call.index));
        }
        for &index in lost {
            self.gaps
                .push(Site::new(&test.file, test.call_sites[index].bytes.clone()));
        }
    }

    pub fn changed(&self, before: &'a TestFact, other: &Self, after: &'a TestFact) -> bool {
        let a = self.get(before).iter().map(|call| call.key);
        let b = other.get(after).iter().map(|call| call.key);
        !a.eq(b)
    }
}

fn unique_signature<'a>(
    peers: &[&'a TestFact],
    links: &Links<'_>,
    signature: &str,
) -> Option<&'a TestFact> {
    let mut matches = peers
        .iter()
        .copied()
        .filter(|t| links.signature(t) == signature);
    let first = matches.next()?;
    (!signature.is_empty() && matches.next().is_none()).then_some(first)
}

/// Retain other resolved calls even when the missing occurrence shares their
/// spelling. A name removed altogether has no surviving call to compare.
fn incomplete(
    test: &TestFact,
    left: &[Call<'_>],
    peer: &TestFact,
    right: &[Call<'_>],
) -> HashSet<usize> {
    let mut lost = HashSet::new();
    let mut occurrences: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, site) in peer.call_sites.iter().enumerate() {
        occurrences.entry(&site.name).or_default().push(i);
    }
    for name in &peer.calls {
        occurrences.entry(name).or_default();
    }
    let linked: HashSet<_> = right.iter().map(|call| call.index).collect();
    let mut ordinals = Vec::new();
    let mut totals = HashMap::<_, usize>::new();
    for site in &test.call_sites {
        let count = totals.entry(site.name.as_str()).or_default();
        ordinals.push(*count);
        *count += 1;
    }
    for call in left {
        let Some(sites) = occurrences.get(call.name) else {
            continue;
        };
        let gap = if sites.len() == totals[call.name] {
            !linked.contains(&sites[ordinals[call.index]])
        } else {
            sites.is_empty() || sites.iter().any(|i| !linked.contains(i))
        };
        if gap {
            lost.insert(call.index);
        }
    }
    lost
}

#[derive(Default)]
struct Declarations<'a> {
    sites: HashMap<Site, Key<'a>>,
    counts: HashMap<Key<'a>, usize>,
    helpers: HashMap<Site, Test<'a>>,
}

impl<'a> Declarations<'a> {
    fn read(
        graph: &'a ArchGraph,
        files: &HashSet<&Path>,
        place: impl Fn(&'a Path) -> &'a Path,
    ) -> Self {
        let mut map = Self::default();
        for (language, test) in all_tests(graph) {
            let Some(span) = &test.declaration else {
                continue;
            };
            if !test.is_test && is_in_test(test, files) {
                map.helpers
                    .insert(Site::new(&test.file, span.clone()), (language, test));
            }
        }
        for function in &graph.functions {
            map.insert(function, place(&function.file), files);
        }
        map
    }

    fn insert(&mut self, f: &'a GraphFunction, path: &'a Path, files: &HashSet<&Path>) {
        let Some((span, signature)) = &f.declaration else {
            return;
        };
        let site = Site::new(&f.file, span.clone());
        if files.contains(f.file.as_path()) && !self.helpers.contains_key(&site) {
            return;
        }
        let key: Key = (&f.language, path, f.scope.as_deref(), &f.name, signature);
        *self.counts.entry(key).or_default() += 1;
        self.sites.insert(site, key);
    }

    fn resolve(&self, graph: &'a ArchGraph, current: &Self) -> Links<'a> {
        let mut links = Links::default();
        for test in graph.tests.values().flatten() {
            self.resolve_calls(test, current, &mut links);
        }
        links
    }

    fn resolve_calls(&self, test: &'a TestFact, current: &Self, links: &mut Links<'a>) {
        let id = std::ptr::from_ref(test);
        if let Some(span) = &test.declaration {
            if let Some(key) = self.sites.get(&Site::new(&test.file, span.clone())) {
                links.signatures.insert(id, key.4);
            }
        }
        for (index, call) in test.call_sites.iter().enumerate() {
            let Some(target) = &call.target else { continue };
            let Some(key) = self.sites.get(target).copied() else {
                links.gaps.push(Site::new(&test.file, call.bytes.clone()));
                continue;
            };
            let count = current.counts.get(&key).copied().unwrap_or(0);
            if self.counts[&key] != 1 || count > 1 {
                links.gaps.push(Site::new(&test.file, call.bytes.clone()));
                continue;
            }
            links.calls.entry(id).or_default().push(Call {
                index,
                name: &call.name,
                helper: self.helpers.get(target).copied(),
                remains: count == 1,
                assertion: call.assertion,
                key,
            });
        }
    }
}

fn all_tests(graph: &ArchGraph) -> impl Iterator<Item = Test<'_>> {
    graph
        .tests
        .iter()
        .flat_map(|(language, tests)| tests.iter().map(move |test| (language, test)))
}
