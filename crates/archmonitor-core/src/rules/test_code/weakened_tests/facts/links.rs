//! Keep identity local to each revision. Raw offsets and SCIP symbols are never
//! compared across the change.
use super::{is_in_test, Test};
use crate::graph::{ArchGraph, GraphFunction};
use archmonitor_plugin_api::{LanguageId, Site, TestFact};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

type Caller<'a> = (&'a Path, u32, &'a str, Option<&'a str>);
type Key<'a> = (&'a LanguageId, &'a Path, Option<&'a str>, &'a str, &'a str);

fn caller(test: &TestFact) -> Caller<'_> {
    (&test.file, test.line, &test.name, test.scope.as_deref())
}

#[derive(Clone, Copy)]
pub(super) struct Call<'a> {
    pub name: &'a str,
    pub helper: Option<Test<'a>>,
    pub remains: bool,
    pub assertion: Option<usize>,
    key: Key<'a>,
}

#[derive(Default)]
pub(super) struct Links<'a> {
    calls: HashMap<Caller<'a>, Vec<Call<'a>>>,
}

impl<'a> Links<'a> {
    pub fn get(&self, test: &'a TestFact) -> &[Call<'a>] {
        self.calls.get(&caller(test)).map_or(&[], Vec::as_slice)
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

        // A gap on one side must not look like the loss of a helper. Match a
        // moved test by its name when the file and scope are no longer available.
        let mut by_name: HashMap<_, Vec<_>> = HashMap::new();
        for (language, tests) in &after.tests {
            for test in tests {
                by_name
                    .entry((language, &test.name, test.is_test))
                    .or_default()
                    .push(test);
            }
        }
        for (language, test) in all_tests(before) {
            let Some(peers) = by_name.get(&(language, &test.name, test.is_test)) else {
                continue;
            };
            let same = peers
                .iter()
                .copied()
                .find(|other| other.file == place(&test.file) && other.scope == test.scope);
            let moved = test.is_test && peers.len() == 1;
            if let Some(peer) = same.or_else(|| moved.then(|| peers[0])) {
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
        if incomplete(a, b, peer) || incomplete(b, a, test) {
            self.calls.remove(&caller(test));
            other.calls.remove(&caller(peer));
        }
    }

    pub fn changed(&self, before: &'a TestFact, other: &Self, after: &'a TestFact) -> bool {
        let a = self.get(before).iter().map(|call| call.key);
        let b = other.get(after).iter().map(|call| call.key);
        !a.eq(b)
    }
}

fn incomplete(left: &[Call<'_>], right: &[Call<'_>], test: &TestFact) -> bool {
    left.iter().any(|call| {
        let linked = right.iter().filter(|c| c.name == call.name).count();
        let sites = test
            .call_sites
            .iter()
            .filter(|c| c.name == call.name)
            .count();
        linked < sites || linked == 0 && test.calls.iter().any(|name| name == call.name)
    })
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
            let calls = test
                .call_sites
                .iter()
                .filter_map(|call| {
                    let target = call.target.as_ref()?;
                    let key = *self.sites.get(target)?;
                    let count = current.counts.get(&key).copied().unwrap_or(0);
                    (self.counts[&key] == 1 && count <= 1).then_some(())?;
                    let helper = self.helpers.get(target).copied();
                    Some(Call {
                        name: &call.name,
                        helper,
                        remains: count == 1,
                        assertion: call.assertion,
                        key,
                    })
                })
                .collect::<Vec<_>>();
            if !calls.is_empty() {
                links.calls.insert(caller(test), calls);
            }
        }
        links
    }
}

fn all_tests(graph: &ArchGraph) -> impl Iterator<Item = Test<'_>> {
    graph
        .tests
        .iter()
        .flat_map(|(language, tests)| tests.iter().map(move |test| (language, test)))
}
