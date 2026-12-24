//! Pairs with `indirect: true`: paths from one package to another, or to a
//! library, through the rest of the project.

mod imports;

use super::{library_target, names_library, LibraryGlobs};
use crate::config::ForbiddenDependency;
use crate::graph::{ArchGraph, GraphPackage, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use crate::rules::support::{
    finding, package_name, package_rule, related_edge, subject_matches_glob,
};
use crate::rules::test_paths::InTestCode;
use crate::scope::{PackageNames, Scoped};
use archmonitor_plugin_api::{PackageId, UnresolvedDependency};
use imports::{Import, Imports};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn findings(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
    globs: &mut LibraryGlobs,
) -> Vec<Finding> {
    let pairs = indirect_pairs(rule_id, graph, policies);
    if pairs.is_empty() {
        return Vec::new();
    }
    let mut imports = Imports::new(rule_id, graph, policies);
    let mut findings = Vec::new();
    for pair in &pairs {
        let libraries = libraries(&mut imports, pair, globs);
        let search = Search::new(&imports, pair, libraries);
        for starts in search.starts().values() {
            findings.extend(search.findings_from(starts));
        }
    }
    findings
}

/// The pairs that ask for paths, each once.
fn indirect_pairs(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
) -> Vec<Scoped<ForbiddenDependency>> {
    let mut pairs: Vec<Scoped<ForbiddenDependency>> = Vec::new();
    for package in graph.packages.values() {
        let Some(rule) = package_rule(policies, package, rule_id) else {
            continue;
        };
        let forbidden = &rule.params.forbidden;
        for pair in forbidden.value.iter().filter(|pair| pair.indirect) {
            let is_known = |known: &Scoped<ForbiddenDependency>| {
                known.directory == forbidden.directory && known.value == *pair
            };
            if !pairs.iter().any(is_known) {
                pairs.push(Scoped::new(&forbidden.directory, pair.clone()));
            }
        }
    }
    pairs
}

/// The imports of the library that the pair names, by the place that has them.
fn libraries<'a>(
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

/// One import on a path, and the index of the one before it.
struct Step {
    import: usize,
    previous: Option<usize>,
}

/// The imports from the start of a path to `step`.
fn path_to(steps: &[Step], step: usize) -> Vec<usize> {
    let previous = |index: &usize| steps[*index].previous;
    let path = std::iter::successors(Some(step), previous);
    let mut path: Vec<usize> = path.map(|index| steps[index].import).collect();
    path.reverse();
    path
}

#[derive(Default)]
struct Found {
    findings: Vec<Finding>,
    /// The paths that end at an import which a comment accepts, with that import.
    accepted: Vec<Vec<usize>>,
}

/// The search for the paths that one pair forbids.
struct Search<'a, 'b> {
    imports: &'b Imports<'a>,
    pair: &'b Scoped<ForbiddenDependency>,
    libraries: HashMap<usize, Vec<&'a UnresolvedDependency>>,
    /// The rules of the packages that the `from` of the pair covers. Their own paths
    /// are reported for them, so no other path goes through them.
    rules: HashMap<&'a PackageId, ResolvedRule>,
    /// The packages that the `to` of the pair names.
    forbidden: HashSet<&'a PackageId>,
    /// How many of them a path can end at.
    ends: usize,
    /// For each place, whether any path leads on from there to what is forbidden.
    /// Most places have none, so a search does not have to look at them.
    leads_on: Vec<bool>,
}

impl<'a, 'b> Search<'a, 'b> {
    fn new(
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
        let mut search = Self {
            imports,
            pair,
            libraries,
            rules,
            forbidden,
            ends: 0,
            leads_on: Vec::new(),
        };
        search.leads_on = search.find_what_leads_on();
        let last = imports
            .all
            .iter()
            .filter(|import| search.is_forbidden(import) && !search.is_covered(import));
        search.ends = last.map(|import| &import.to).collect::<HashSet<_>>().len();
        if imports.all.iter().any(|import| import.is_accepted) {
            // Look on, to find each of them.
            search.ends = usize::MAX;
        }
        search
    }

    /// Go back from everything that is forbidden.
    fn find_what_leads_on(&self) -> Vec<bool> {
        let imports = self.imports;
        // The places that have an import, by each place that it leads to.
        let mut sources: Vec<Vec<usize>> = vec![Vec::new(); imports.at.len()];
        let mut leads_on = vec![false; imports.at.len()];
        let mut open: Vec<usize> = self.libraries.keys().copied().collect();
        for (place, found) in imports.at.iter().enumerate() {
            let found = found.iter().map(|index| &imports.all[*index]);
            for import in found.filter(|import| !self.is_covered(import)) {
                open.extend(self.is_forbidden(import).then_some(place));
                let targets = import.targets.iter();
                targets.for_each(|target| sources[*target].push(place));
            }
        }
        while let Some(place) = open.pop() {
            if !std::mem::replace(&mut leads_on[place], true) {
                open.extend(&sources[place]);
            }
        }
        leads_on
    }

    /// The imports of each package that the `from` of the pair covers.
    fn starts(&self) -> BTreeMap<&PackageId, Vec<usize>> {
        let mut starts: BTreeMap<&PackageId, Vec<usize>> = BTreeMap::new();
        for (index, import) in self.imports.all.iter().enumerate() {
            if self.is_covered(import) {
                starts.entry(&import.from).or_default().push(index);
            }
        }
        starts
    }

    /// The findings of one package. An import that a comment accepts is on none of its
    /// paths, so that another way is still found. The paths through it become findings
    /// of their own, which stand at the import, so that the comment suppresses them.
    fn findings_from(&self, starts: &[usize]) -> Vec<Finding> {
        let is_accepted = |index: &usize| self.imports.all[*index].is_accepted;
        let (accepted, open): (Vec<usize>, Vec<usize>) =
            starts.iter().partition(|index| is_accepted(index));
        let mut found = self.paths_from(&[], &open);
        let mut findings = found.findings;
        found
            .accepted
            .extend(accepted.into_iter().map(|start| vec![start]));
        let mut left = found.accepted;
        let mut seen = HashSet::new();
        while let Some(mut path) = left.pop() {
            let Some(last) = path.pop().filter(|last| seen.insert(*last)) else {
                continue;
            };
            let found = self.paths_from(&path, &[last]);
            let edge = self.imports.all[last].edge;
            findings.extend(found.findings.into_iter().map(|finding| Finding {
                file: Some(edge.from_file.clone()),
                line: Some(edge.line),
                ..finding
            }));
            left.extend(found.accepted);
        }
        findings
    }

    /// The shortest path to each forbidden package, or to the forbidden library, that
    /// goes on from `before` with one of `starts`. What the package imports itself is no
    /// path. The rule reports it as well, but one of the two can go away without the
    /// other.
    fn paths_from(&self, before: &[usize], starts: &[usize]) -> Found {
        let all = &self.imports.all;
        let mut found = Found::default();
        let first = before.first().or(starts.first()).map(|index| &all[*index]);
        let Some((package, rule)) =
            first.and_then(|it| Some((&it.from, self.rules.get(&it.edge.from_package)?)))
        else {
            return found;
        };
        let mut steps: Vec<Step> = Vec::new();
        self.push_steps(&mut steps, starts, rule, None);
        let mut reported = HashSet::new();
        let mut seen = HashSet::new();
        let mut here = 0;
        while let Some(step) = steps.get(here) {
            if self.pair.value.to.is_some() && reported.len() == self.ends {
                break;
            }
            let import = &all[step.import];
            let is_start = step.previous.is_none();
            let path = || [before, &path_to(&steps, here)].concat();
            let mut places = Vec::new();
            if import.to == *package {
                // Back at the start.
            } else if import.is_accepted && !is_start {
                found.accepted.push(path());
            } else if self.is_forbidden(import) {
                let is_direct = is_start && before.is_empty();
                let is_new = !is_direct && reported.insert(&import.to);
                let finding = is_new.then(|| self.finding(rule, &path(), None));
                found.findings.extend(finding);
            } else {
                places.extend(import.targets.iter().copied());
                places.retain(|place| self.leads_on[*place] && seen.insert(*place));
            }
            let (libraries, is_open) = self.library_findings(&places, rule, &path());
            found.findings.extend(libraries);
            if is_open {
                return found;
            }
            for place in places {
                let next = self.imports.at[place].iter().copied();
                let next: Vec<_> = next.filter(|it| !self.is_covered(&all[*it])).collect();
                self.push_steps(&mut steps, &next, rule, Some(here));
            }
            here += 1;
        }
        found
    }

    fn push_steps(
        &self,
        steps: &mut Vec<Step>,
        imports: &[usize],
        rule: &ResolvedRule,
        previous: Option<usize>,
    ) {
        let all = &self.imports.all;
        let counted = imports.iter().copied().filter(|index| {
            let import = &all[*index];
            let leads_on = |place: &usize| self.leads_on[*place];
            !(rule.params.skip_tests && import.in_test)
                && (self.is_forbidden(import) || import.targets.iter().any(leads_on))
        });
        steps.extend(counted.map(|import| Step { import, previous }));
    }

    fn is_covered(&self, import: &Import<'a>) -> bool {
        self.rules.contains_key(&import.edge.from_package)
    }

    fn is_forbidden(&self, import: &Import<'a>) -> bool {
        self.forbidden.contains(&import.edge.to_package)
    }

    /// The findings about the library in `places`, up to the first one that no comment
    /// accepts, and whether there is such a one. The others stand where the comment is.
    fn library_findings(
        &self,
        places: &[usize],
        rule: &ResolvedRule,
        path: &[usize],
    ) -> (Vec<Finding>, bool) {
        let mut findings = Vec::new();
        for library in places.iter().flat_map(|it| self.libraries_at(*it, rule)) {
            let mut finding = self.finding(rule, path, Some(library));
            let is_accepted = self.imports.is_accepted(&library.from_file, library.line);
            if is_accepted {
                finding.file = Some(library.from_file.clone());
                finding.line = Some(library.line);
            }
            findings.push(finding);
            if !is_accepted {
                return (findings, true);
            }
        }
        (findings, false)
    }

    /// The imports of the forbidden library in this place, from files that `from` does
    /// not cover.
    fn libraries_at<'c>(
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

    /// The path stays out of the message, so a baseline accepts the finding when
    /// another path becomes the shortest one.
    fn finding(
        &self,
        rule: &ResolvedRule,
        path: &[usize],
        library: Option<&UnresolvedDependency>,
    ) -> Finding {
        let graph = self.imports.graph;
        let path = path.iter().map(|index| self.imports.all[*index].edge);
        let path: Vec<&ResolvedEdge> = path.collect();
        let (first, last) = (path[0], path[path.len() - 1]);
        let from = package_name(graph, &first.from_package);
        let pair = &self.pair.value;
        let target = match (&pair.to, &pair.external) {
            (Some(to), _) => {
                let name = package_name(graph, &last.to_package);
                format!(
                    "package {name} through other packages ({} -> {to})",
                    pair.from
                )
            }
            (None, library) => {
                let library = library.as_deref().unwrap_or_default();
                format!("library {library} through other packages")
            }
        };
        let mut finding = finding(
            self.imports.rule_id,
            rule.severity,
            format!("package {from} is forbidden from reaching {target}"),
            Some(first.from_file.clone()),
            Some(first.line),
            Some(from.to_string()),
            None,
        );
        finding.related = path.iter().map(|edge| related_edge(graph, edge)).collect();
        finding.related.extend(library.map(|item| {
            let package = item.from_package.as_ref().unwrap_or(&last.to_package);
            let package = package_name(graph, package);
            RelatedLocation {
                file: item.from_file.clone(),
                line: Some(item.line),
                message: format!("{package} depends on {}", library_target(item)),
            }
        }));
        finding
    }
}
