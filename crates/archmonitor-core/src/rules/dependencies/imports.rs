//! The imports of a project as a graph of places, for the search of paths.

use super::hidden::HiddenFiles;
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::rules::support::{edge_is_resolved, path_excluded};
use crate::rules::test_code::InTestCode;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Where a path goes on.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Place<'a> {
    File(&'a Path),
    /// Any file of the package.
    Package(PackageId),
}

/// One import, with what every search needs to know about it.
pub(in crate::rules) struct Import<'a> {
    pub(in crate::rules) edge: &'a ResolvedEdge,
    /// The package with the import, and the one it leads to. Packages that languages
    /// share count as one.
    pub(in crate::rules) from: PackageId,
    pub(in crate::rules) to: PackageId,
    pub(in crate::rules) in_test: bool,
    /// Whether a comment accepts it.
    pub(in crate::rules) is_accepted: bool,
    /// The places where a path goes on after it.
    pub(in crate::rules) targets: Vec<usize>,
}

/// The imports of the project. Files that the rule excludes have none.
pub(in crate::rules) struct Imports<'a> {
    pub(in crate::rules) rule_id: &'a str,
    pub(in crate::rules) graph: &'a ArchGraph,
    pub(in crate::rules) policies: &'a PolicyIndex,
    /// The files and lines of imports that a comment accepts.
    accepted: &'a BTreeSet<(PathBuf, u32)>,
    pub(in crate::rules) all: Vec<Import<'a>>,
    /// The number of each place.
    places: HashMap<Place<'a>, usize>,
    /// The imports in each place, as indexes of `all`.
    pub(in crate::rules) at: Vec<Vec<usize>>,
}

impl<'a> Imports<'a> {
    pub(in crate::rules) fn new(
        rule_id: &'a str,
        graph: &'a ArchGraph,
        policies: &'a PolicyIndex,
        accepted: &'a BTreeSet<(PathBuf, u32)>,
    ) -> Self {
        let mut imports = Self {
            rule_id,
            graph,
            policies,
            accepted,
            all: Vec::new(),
            places: HashMap::new(),
            at: Vec::new(),
        };
        let hidden = HiddenFiles::new(graph);
        for edge in graph.edges.iter().filter(|edge| is_use(graph, edge)) {
            if imports.is_excluded(&edge.from_package, &edge.from_file) {
                continue;
            }
            let index = imports.all.len();
            let import = imports.import(edge, &hidden);
            imports.all.push(import);
            for place in imports.places_of(&edge.from_package, &edge.from_file) {
                imports.at[place].push(index);
            }
        }
        imports
    }

    fn import(&mut self, edge: &'a ResolvedEdge, hidden: &HiddenFiles<'a>) -> Import<'a> {
        let package = self.graph.packages.get(&edge.to_package);
        // A path that enters such a package may go on from any of its files.
        let whole = &self.graph.whole_package_languages;
        let is_whole = package.is_some_and(|package| whole.contains(&package.language));
        let to = self.graph.shared_id(&edge.to_package);
        let mut targets = Vec::new();
        match &edge.to_file {
            Some(file) if !is_whole => {
                targets.push(self.number(Place::File(file)));
                for file in hidden.behind(edge, file) {
                    targets.push(self.number(Place::File(file)));
                }
            }
            _ => targets.push(self.number(Place::Package(to.clone()))),
        }
        Import {
            edge,
            from: self.graph.shared_id(&edge.from_package),
            to,
            in_test: edge.is_in_test_code(self.graph, self.policies),
            is_accepted: self.is_accepted(&edge.from_file, edge.line),
            targets,
        }
    }

    /// The places that a path may have entered to get to an import in this file.
    pub(in crate::rules) fn places_of(
        &mut self,
        package: &PackageId,
        file: &'a Path,
    ) -> [usize; 2] {
        let package = self.graph.shared_id(package);
        [Place::File(file), Place::Package(package)].map(|place| self.number(place))
    }

    fn number(&mut self, place: Place<'a>) -> usize {
        let next = self.places.len();
        let number = *self.places.entry(place).or_insert(next);
        if number == next {
            self.at.push(Vec::new());
        }
        number
    }

    /// Whether a comment accepts the import on this line.
    pub(in crate::rules) fn is_accepted(&self, file: &Path, line: u32) -> bool {
        let place = (file.to_path_buf(), line);
        self.accepted.contains(&place)
    }

    /// Whether the `exclude` of the rule names the file, or its directory. Its imports
    /// are accepted then, so no path goes through them.
    pub(in crate::rules) fn is_excluded(&self, package: &PackageId, file: &Path) -> bool {
        let package = self.graph.packages.get(package);
        let policy = package.map(|item| self.policies.for_package(item));
        let rule = policy.as_ref().and_then(|it| it.rule(self.rule_id));
        rule.is_some_and(|rule| path_excluded(file, &rule.params.exclude))
    }
}

/// Whether an edge stands for code that uses other code of the project.
fn is_use(graph: &ArchGraph, edge: &ResolvedEdge) -> bool {
    let from = graph.packages.get(&edge.from_package);
    edge_is_resolved(graph, &edge.to_package)
        && from.is_some_and(|from| !edge.is_rust_mod_declaration(from))
}

/// One import on a path, and the index of the one before it.
pub(in crate::rules) struct Step {
    pub(in crate::rules) import: usize,
    pub(in crate::rules) previous: Option<usize>,
}

/// The imports from the start of a path to `step`.
pub(in crate::rules) fn path_to(steps: &[Step], step: usize) -> Vec<usize> {
    let previous = |index: &usize| steps[*index].previous;
    let path = std::iter::successors(Some(step), previous);
    let mut path: Vec<usize> = path.map(|index| steps[index].import).collect();
    path.reverse();
    path
}
