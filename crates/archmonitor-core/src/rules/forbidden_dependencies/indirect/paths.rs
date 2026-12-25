//! What one pair forbids, and which places of the project lead there.

use super::imports::{Import, Imports};
use crate::config::ForbiddenDependency;
use crate::graph::GraphPackage;
use crate::policy::ResolvedRule;
use crate::rules::forbidden_dependencies::{library_target, names_library, LibraryGlobs};
use crate::rules::support::{package_rule, subject_matches_glob};
use crate::rules::test_paths::InTestCode;
use crate::scope::{PackageNames, Scoped};
use archmonitor_plugin_api::{PackageId, UnresolvedDependency};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The paths that one pair forbids.
pub(super) struct Paths<'a, 'b> {
    pub(super) imports: &'b Imports<'a>,
    pub(super) pair: &'b Scoped<ForbiddenDependency>,
    /// The imports of the forbidden library, by the place that has them.
    pub(super) libraries: HashMap<usize, Vec<&'a UnresolvedDependency>>,
    /// The rules of the packages that the `from` of the pair covers. Their own paths
    /// are reported for them, so no other path goes through them.
    pub(super) rules: HashMap<&'a PackageId, ResolvedRule>,
    /// The packages that the `to` of the pair names.
    forbidden: HashSet<&'a PackageId>,
}

/// What a path ends at: a forbidden package, or the library.
pub(super) type End<'b> = Option<&'b PackageId>;

/// A few of the packages at one side of a place. More tell nothing new.
pub(super) struct Known<T>(Vec<Vec<T>>);

impl<T: PartialEq + Copy> Known<T> {
    const ENOUGH: usize = 3;

    pub(super) fn new(places: usize) -> Self {
        Self((0..places).map(|_| Vec::new()).collect())
    }

    pub(super) fn at(&self, place: usize) -> &[T] {
        &self.0[place]
    }

    /// Whether it was worth to add.
    pub(super) fn add(&mut self, place: usize, item: T) -> bool {
        let known = &mut self.0[place];
        let is_new = known.len() < Self::ENOUGH && !known.contains(&item);
        known.extend(is_new.then_some(item));
        is_new
    }
}

impl<'a, 'b> Paths<'a, 'b> {
    pub(super) fn new(
        imports: &'b Imports<'a>,
        pair: &'b Scoped<ForbiddenDependency>,
        libraries: HashMap<usize, Vec<&'a UnresolvedDependency>>,
    ) -> Self {
        let graph = imports.graph;
        let mut rules = HashMap::new();
        let mut forbidden = HashSet::new();
        for (id, package) in &graph.packages {
            let to = pair.value.to.as_ref();
            if to.is_some_and(|to| matches_package(to, pair, package)) {
                forbidden.insert(id);
            }
            let covers = matches_package(&pair.value.from, pair, package);
            let rule = package_rule(imports.policies, package, imports.rule_id);
            let has_pair = |rule: &ResolvedRule| {
                let forbidden = &rule.params.forbidden;
                forbidden.directory == pair.directory && forbidden.value.contains(&pair.value)
            };
            rules.extend(
                rule.filter(|rule| covers && has_pair(rule))
                    .map(|it| (id, it)),
            );
        }
        Self {
            imports,
            pair,
            libraries,
            rules,
            forbidden,
        }
    }

    /// What the paths from each place end at, if they go only through the imports and
    /// to the libraries that count.
    pub(super) fn ends(
        &self,
        counts: &dyn Fn(&Import<'a>) -> bool,
        library_counts: &dyn Fn(&UnresolvedDependency) -> bool,
    ) -> Known<End<'b>> {
        let imports = self.imports;
        // The places that have an import, by each place that it leads to.
        let mut sources: Vec<Vec<usize>> = vec![Vec::new(); imports.at.len()];
        let mut open: Vec<(usize, End)> = Vec::new();
        for (place, found) in imports.at.iter().enumerate() {
            let found = found.iter().map(|index| &imports.all[*index]);
            let found = found.filter(|import| !self.is_covered(import) && counts(import));
            let (last, inner): (Vec<_>, Vec<_>) = found.partition(|it| self.is_forbidden(it));
            open.extend(last.into_iter().map(|import| (place, Some(&import.to))));
            let targets = inner.into_iter().flat_map(|import| &import.targets);
            targets.for_each(|target| sources[*target].push(place));
        }
        for (place, items) in &self.libraries {
            open.extend(
                items
                    .iter()
                    .any(|it| library_counts(it))
                    .then_some((*place, None)),
            );
        }
        let mut ends = Known::new(imports.at.len());
        while let Some((place, end)) = open.pop() {
            if ends.add(place, end) {
                open.extend(sources[place].iter().map(|source| (*source, end)));
            }
        }
        ends
    }

    /// The imports of each package that the `from` of the pair covers.
    pub(super) fn starts(&self) -> BTreeMap<&PackageId, Vec<usize>> {
        let mut starts: BTreeMap<&PackageId, Vec<usize>> = BTreeMap::new();
        for (index, import) in self.imports.all.iter().enumerate() {
            if self.is_covered(import) {
                starts.entry(&import.from).or_default().push(index);
            }
        }
        starts
    }

    pub(super) fn is_covered(&self, import: &Import<'a>) -> bool {
        self.rules.contains_key(&import.edge.from_package)
    }

    pub(super) fn is_forbidden(&self, import: &Import<'a>) -> bool {
        self.forbidden.contains(&import.edge.to_package)
    }

    /// The imports of the forbidden library in this place, from files that `from` does
    /// not cover.
    pub(super) fn libraries_at<'c>(
        &'c self,
        place: usize,
        rule: &'c ResolvedRule,
    ) -> impl Iterator<Item = &'a UnresolvedDependency> + 'c {
        let (graph, policies) = (self.imports.graph, self.imports.policies);
        let items = self.libraries.get(&place).into_iter().flatten().copied();
        items.filter(move |item| {
            let package = item.from_package.as_ref();
            package.is_some_and(|package| !self.rules.contains_key(package))
                && !(rule.params.skip_tests && item.is_in_test_code(graph, policies))
        })
    }
}

/// The imports of the library that the pair names, by the place that has them.
pub(super) fn libraries<'a>(
    imports: &mut Imports<'a>,
    pair: &Scoped<ForbiddenDependency>,
    globs: &mut LibraryGlobs,
) -> HashMap<usize, Vec<&'a UnresolvedDependency>> {
    let mut libraries: HashMap<usize, Vec<_>> = HashMap::new();
    let Some(library) = &pair.value.external else {
        return libraries;
    };
    let graph = imports.graph;
    for item in &graph.unresolved {
        let Some(id) = &item.from_package else {
            continue;
        };
        let language = graph.packages.get(id).map(|package| &package.language);
        let is_library = language.is_some_and(|language| {
            let glob = globs.get(library, language);
            glob.is_some_and(|glob| names_library(glob, library_target(item), language))
        });
        if is_library && !imports.is_excluded(id, &item.from_file) {
            for place in imports.places_of(id, &item.from_file) {
                libraries.entry(place).or_default().push(item);
            }
        }
    }
    libraries
}

fn matches_package(glob: &str, pair: &Scoped<ForbiddenDependency>, package: &GraphPackage) -> bool {
    subject_matches_glob(glob, &PackageNames::new(&pair.directory, package))
}
