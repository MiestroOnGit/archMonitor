//! Pairs with `indirect: true`: paths from one package to another, or to a
//! library, through the rest of the project.

use super::{library_target, names_library, LibraryGlobs};
use crate::config::ForbiddenDependency;
use crate::graph::{ArchGraph, GraphPackage, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use crate::rules::support::{
    edge_is_resolved, finding, import_rule, package_name, package_rule, related_edge,
    subject_matches_glob,
};
use crate::rules::test_paths::InTestCode;
use crate::scope::{PackageNames, Scoped};
use archmonitor_plugin_api::{PackageId, UnresolvedDependency};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Languages whose files use the others of their package without an import. A path
/// that enters such a package may go on from any of its files.
const WHOLE_PACKAGE_LANGUAGES: &[&str] = &["java", "kotlin", "csharp", "go"];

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
    let imports = Imports::new(rule_id, graph, policies);
    let mut findings = Vec::new();
    for pair in &pairs {
        let search = Search::new(&imports, pair, globs);
        for (package, starts) in search.starts() {
            findings.extend(search.paths_from(&package, &starts));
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

/// Where a path goes on.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Place<'a> {
    File(&'a Path),
    /// Any file of the package.
    Package(PackageId),
}

/// The imports of the project, by the place that has them.
struct Imports<'a> {
    rule_id: &'a str,
    graph: &'a ArchGraph,
    policies: &'a PolicyIndex,
    edges: HashMap<Place<'a>, Vec<&'a ResolvedEdge>>,
}

impl<'a> Imports<'a> {
    fn new(rule_id: &'a str, graph: &'a ArchGraph, policies: &'a PolicyIndex) -> Self {
        let mut imports = Self {
            rule_id,
            graph,
            policies,
            edges: HashMap::new(),
        };
        for edge in graph.edges.iter().filter(|edge| is_use(graph, edge)) {
            for place in imports.places(&edge.from_package, &edge.from_file) {
                imports.edges.entry(place).or_default().push(edge);
            }
        }
        imports
    }

    fn places(&self, package: &PackageId, file: &'a Path) -> [Place<'a>; 2] {
        let package = self.graph.shared_id(package);
        [Place::File(file), Place::Package(package)]
    }

    /// Where a path goes on after `edge`.
    fn target(&self, edge: &'a ResolvedEdge) -> Place<'a> {
        let package = self.graph.packages.get(&edge.to_package);
        let is_whole = package
            .is_some_and(|package| WHOLE_PACKAGE_LANGUAGES.contains(&package.language.as_str()));
        match &edge.to_file {
            Some(file) if !is_whole => Place::File(file),
            _ => Place::Package(self.graph.shared_id(&edge.to_package)),
        }
    }

    /// The rule for an import, if the `from` of `pair` covers its package.
    fn rule_of(
        &self,
        pair: &Scoped<ForbiddenDependency>,
        package: &PackageId,
        file: &Path,
    ) -> Option<ResolvedRule> {
        let package = self.graph.packages.get(package)?;
        if !matches_package(&pair.value.from, pair, package) {
            return None;
        }
        let rule = import_rule(self.policies, package, file, self.rule_id)?;
        let forbidden = &rule.params.forbidden;
        let has_pair =
            forbidden.directory == pair.directory && forbidden.value.contains(&pair.value);
        has_pair.then_some(rule)
    }
}

/// Whether an edge stands for code that uses other code of the project.
fn is_use(graph: &ArchGraph, edge: &ResolvedEdge) -> bool {
    let from = graph.packages.get(&edge.from_package);
    edge_is_resolved(graph, &edge.to_package)
        && from.is_some_and(|from| !edge.is_rust_mod_declaration(from))
}

fn matches_package(glob: &str, pair: &Scoped<ForbiddenDependency>, package: &GraphPackage) -> bool {
    subject_matches_glob(glob, &PackageNames::new(&pair.directory, package))
}

/// One import on a path, and the index of the one before it.
struct Step<'a> {
    edge: &'a ResolvedEdge,
    previous: Option<usize>,
}

/// The search for the paths that one pair forbids.
struct Search<'a, 'b> {
    imports: &'b Imports<'a>,
    pair: &'b Scoped<ForbiddenDependency>,
    /// The imports of the library that the pair names.
    libraries: HashMap<Place<'a>, Vec<&'a UnresolvedDependency>>,
    /// The rules of the files that the `from` of the pair covers. Their own paths are
    /// reported for them, so no other path goes through them.
    rules: HashMap<(&'a PackageId, &'a Path), ResolvedRule>,
}

impl<'a, 'b> Search<'a, 'b> {
    fn new(
        imports: &'b Imports<'a>,
        pair: &'b Scoped<ForbiddenDependency>,
        globs: &mut LibraryGlobs,
    ) -> Self {
        let mut search = Self {
            imports,
            pair,
            libraries: HashMap::new(),
            rules: HashMap::new(),
        };
        let graph = imports.graph;
        for edge in &graph.edges {
            search.cover(&edge.from_package, &edge.from_file);
        }
        let Some(library) = &pair.value.external else {
            return search;
        };
        for item in &graph.unresolved {
            let Some(package) = &item.from_package else {
                continue;
            };
            let language = graph.packages.get(package).map(|package| &package.language);
            let is_library = language.is_some_and(|language| {
                let glob = globs.get(library, language);
                glob.is_some_and(|glob| names_library(glob, library_target(item), language))
            });
            if !is_library {
                continue;
            }
            search.cover(package, &item.from_file);
            for place in imports.places(package, &item.from_file) {
                search.libraries.entry(place).or_default().push(item);
            }
        }
        search
    }

    /// Remember the rule of a file, if the `from` of the pair covers it.
    fn cover(&mut self, package: &'a PackageId, file: &'a Path) {
        let key = (package, file);
        if !self.rules.contains_key(&key) {
            let rule = self.imports.rule_of(self.pair, package, file);
            self.rules.extend(rule.map(|rule| (key, rule)));
        }
    }

    /// The imports of each package that the `from` of the pair covers.
    fn starts(&self) -> BTreeMap<PackageId, Vec<&'a ResolvedEdge>> {
        let mut starts: BTreeMap<PackageId, Vec<&ResolvedEdge>> = BTreeMap::new();
        let graph = self.imports.graph;
        for edge in graph.edges.iter().filter(|edge| is_use(graph, edge)) {
            if self.is_covered(&edge.from_package, &edge.from_file) {
                let package = graph.shared_id(&edge.from_package);
                starts.entry(package).or_default().push(edge);
            }
        }
        starts
    }

    /// The shortest path to each forbidden package, or to the forbidden library. What
    /// the package imports itself is no path, because the rule reports it anyway.
    fn paths_from(&self, package: &PackageId, starts: &[&'a ResolvedEdge]) -> Vec<Finding> {
        let graph = self.imports.graph;
        let Some(rule) = starts.first().and_then(|edge| {
            self.rules
                .get(&(&edge.from_package, edge.from_file.as_path()))
        }) else {
            return Vec::new();
        };
        let mut findings = Vec::new();
        if self
            .library_at(&Place::Package(package.clone()), rule, true)
            .is_some()
        {
            return findings;
        }
        let mut steps: Vec<Step> = Vec::new();
        self.push_steps(&mut steps, starts, rule, None);
        let direct = steps.iter().map(|step| &step.edge.to_package);
        let mut reported: HashSet<PackageId> = direct.map(|id| graph.shared_id(id)).collect();
        let mut seen = HashSet::new();
        let mut index = 0;
        while let Some(edge) = steps.get(index).map(|step| step.edge) {
            let here = index;
            index += 1;
            let to = graph.shared_id(&edge.to_package);
            if to == *package {
                continue;
            }
            if self.is_forbidden(&edge.to_package) {
                let is_new = reported.insert(to);
                findings.extend(is_new.then(|| self.finding(rule, &path_to(&steps, here), None)));
                continue;
            }
            let place = self.imports.target(edge);
            if !seen.insert(place.clone()) {
                continue;
            }
            if let Some(library) = self.library_at(&place, rule, false) {
                findings.push(self.finding(rule, &path_to(&steps, here), Some(library)));
                return findings;
            }
            if let Some(next) = self.imports.edges.get(&place) {
                let next = next.iter().copied();
                let next: Vec<_> = next
                    .filter(|edge| !self.is_covered(&edge.from_package, &edge.from_file))
                    .collect();
                self.push_steps(&mut steps, &next, rule, Some(here));
            }
        }
        findings
    }

    fn push_steps(
        &self,
        steps: &mut Vec<Step<'a>>,
        edges: &[&'a ResolvedEdge],
        rule: &ResolvedRule,
        previous: Option<usize>,
    ) {
        let (graph, policies) = (self.imports.graph, self.imports.policies);
        let edges = edges.iter().copied();
        let counted =
            edges.filter(|edge| !rule.params.skip_tests || !edge.is_in_test_code(graph, policies));
        steps.extend(counted.map(|edge| Step { edge, previous }));
    }

    fn is_covered(&self, package: &'a PackageId, file: &'a Path) -> bool {
        self.rules.contains_key(&(package, file))
    }

    fn is_forbidden(&self, package: &PackageId) -> bool {
        let package = self.imports.graph.packages.get(package);
        let to = self.pair.value.to.as_ref();
        to.zip(package)
            .is_some_and(|(to, package)| matches_package(to, self.pair, package))
    }

    /// An import of the forbidden library in this place, from a file that `from`
    /// covers or from one that it does not.
    fn library_at(
        &self,
        place: &Place<'a>,
        rule: &ResolvedRule,
        covered: bool,
    ) -> Option<&'a UnresolvedDependency> {
        let (graph, policies) = (self.imports.graph, self.imports.policies);
        let mut items = self.libraries.get(place)?.iter().copied();
        items.find(|item| {
            let Some(package) = &item.from_package else {
                return false;
            };
            self.is_covered(package, &item.from_file) == covered
                && !(rule.params.skip_tests && item.is_in_test_code(graph, policies))
        })
    }

    /// The path stays out of the message, so a baseline accepts the finding when
    /// another path becomes the shortest one.
    fn finding(
        &self,
        rule: &ResolvedRule,
        path: &[&'a ResolvedEdge],
        library: Option<&UnresolvedDependency>,
    ) -> Finding {
        let graph = self.imports.graph;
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

/// The imports from the start of a path to `step`.
fn path_to<'a>(steps: &[Step<'a>], step: usize) -> Vec<&'a ResolvedEdge> {
    let previous = |index: &usize| steps[*index].previous;
    let mut path: Vec<_> = std::iter::successors(Some(step), previous)
        .map(|index| steps[index].edge)
        .collect();
    path.reverse();
    path
}
