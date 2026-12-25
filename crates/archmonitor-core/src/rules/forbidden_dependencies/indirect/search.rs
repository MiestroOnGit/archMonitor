//! The search for the shortest forbidden paths of a package.

use super::imports::Import;
use super::paths::{End, Known, Paths};
use crate::graph::ResolvedEdge;
use crate::policy::ResolvedRule;
use crate::report::{Finding, RelatedLocation};
use crate::rules::forbidden_dependencies::library_target;
use crate::rules::support::{finding, package_name, related_edge};
use archmonitor_plugin_api::UnresolvedDependency;
use std::collections::HashSet;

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

/// The search for paths without the imports that a comment accepts.
pub(super) struct Search<'a, 'b, 'c> {
    paths: &'c Paths<'a, 'b>,
    /// What the paths from each place end at. Most places have none, so a search does
    /// not have to look at them.
    ends: Known<End<'b>>,
    /// How many forbidden packages a path can end at.
    forbidden: usize,
}

impl<'a, 'b, 'c> Search<'a, 'b, 'c> {
    pub(super) fn new(paths: &'c Paths<'a, 'b>) -> Self {
        let imports = paths.imports;
        let last = imports.all.iter().filter(|import| {
            !import.is_accepted && paths.is_forbidden(import) && !paths.is_covered(import)
        });
        let is_open =
            |item: &UnresolvedDependency| !imports.is_accepted(&item.from_file, item.line);
        Self {
            paths,
            ends: paths.ends(&|import| !import.is_accepted, &is_open),
            forbidden: last.map(|import| &import.to).collect::<HashSet<_>>().len(),
        }
    }

    /// The shortest path to each forbidden package, or to the forbidden library, that
    /// starts with one of the imports of a package. What the package imports itself is
    /// no path. The rule reports it as well, but one of the two can go away without the
    /// other.
    pub(super) fn findings_from(&self, starts: &[usize]) -> Vec<Finding> {
        let paths = self.paths;
        let all = &paths.imports.all;
        let mut findings = Vec::new();
        let first = starts.first().map(|index| &all[*index]);
        let Some((package, rule)) =
            first.and_then(|it| Some((&it.from, paths.rules.get(&it.edge.from_package)?)))
        else {
            return findings;
        };
        let mut steps: Vec<Step> = Vec::new();
        self.push_steps(&mut steps, starts, rule, None);
        let mut reported = HashSet::new();
        let mut seen = HashSet::new();
        let mut here = 0;
        while let Some(step) = steps.get(here) {
            if paths.pair.value.to.is_some() && reported.len() == self.forbidden {
                break;
            }
            let import = &all[step.import];
            let mut places = Vec::new();
            if import.to == *package {
                // Back at the start.
            } else if paths.is_forbidden(import) {
                let is_new = step.previous.is_some() && reported.insert(&import.to);
                findings.extend(is_new.then(|| self.finding(rule, &path_to(&steps, here), None)));
            } else {
                places.extend(import.targets.iter().copied());
                places.retain(|place| !self.ends.at(*place).is_empty() && seen.insert(*place));
            }
            let mut libraries = places.iter().flat_map(|it| paths.libraries_at(*it, rule));
            let is_open = |item: &&UnresolvedDependency| {
                !paths.imports.is_accepted(&item.from_file, item.line)
            };
            if let Some(library) = libraries.find(is_open) {
                findings.push(self.finding(rule, &path_to(&steps, here), Some(library)));
                break;
            }
            for place in places {
                let next = paths.imports.at[place].iter().copied();
                let next: Vec<_> = next.filter(|it| !paths.is_covered(&all[*it])).collect();
                self.push_steps(&mut steps, &next, rule, Some(here));
            }
            here += 1;
        }
        findings
    }

    fn push_steps(
        &self,
        steps: &mut Vec<Step>,
        imports: &[usize],
        rule: &ResolvedRule,
        previous: Option<usize>,
    ) {
        let counted = imports.iter().copied().filter(|index| {
            let import: &Import = &self.paths.imports.all[*index];
            let leads_on = |place: &usize| !self.ends.at(*place).is_empty();
            !import.is_accepted
                && !(rule.params.skip_tests && import.in_test)
                && (self.paths.is_forbidden(import) || import.targets.iter().any(leads_on))
        });
        steps.extend(counted.map(|import| Step { import, previous }));
    }

    /// The path stays out of the message, so a baseline accepts the finding when
    /// another path becomes the shortest one.
    fn finding(
        &self,
        rule: &ResolvedRule,
        path: &[usize],
        library: Option<&UnresolvedDependency>,
    ) -> Finding {
        let graph = self.paths.imports.graph;
        let path = path.iter().map(|index| self.paths.imports.all[*index].edge);
        let path: Vec<&ResolvedEdge> = path.collect();
        let (first, last) = (path[0], path[path.len() - 1]);
        let from = package_name(graph, &first.from_package);
        let pair = &self.paths.pair.value;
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
            self.paths.imports.rule_id,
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
