//! Keep imports that cannot coexist in separate graphs. Metrics still see all source.
pub(crate) mod assignments;
use super::ArchGraph;
use crate::report::Finding;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub(crate) struct Projection {
    pub names: Vec<String>,
    pub graph: ArchGraph,
}

impl ArchGraph {
    /// A proposed import uses the same build views as a real one.
    pub(crate) fn by_build(&self, evaluate: impl Fn(&Self) -> Vec<Finding>) -> Vec<Finding> {
        if self.projections.is_empty() {
            return evaluate(self);
        }
        let mut keys = BTreeMap::new();
        let mut found: Vec<Finding> = Vec::new();
        for projection in &self.projections {
            let mut counts = BTreeMap::new();
            for item in evaluate(&projection.graph) {
                let key = (
                    item.file.clone(),
                    item.line,
                    item.package.clone(),
                    item.message.clone(),
                    item.dependencies.clone(),
                );
                let count = counts.entry(key.clone()).or_insert(0);
                *count += 1;
                let index = *keys.entry((key, *count)).or_insert(found.len());
                match found.get_mut(index) {
                    Some(prior) => prior.builds.extend(projection.names.iter().cloned()),
                    None => found.push(Finding {
                        builds: projection.names.clone(),
                        ..item
                    }),
                }
            }
        }
        found
    }

    /// Inspection and suppression comments see every import exactly once.
    pub(crate) fn union_imports(&mut self) {
        let mut seen = BTreeSet::new();
        let mut missing = BTreeSet::new();
        self.edges.clear();
        self.unresolved.clear();
        for projection in &self.projections {
            let graph = &projection.graph;
            for (id, pkg) in &graph.packages {
                self.packages
                    .entry(id.clone())
                    .or_insert_with(|| pkg.clone());
            }
            let fresh = graph.edges.iter().filter(|e| {
                seen.insert((
                    &e.from_package,
                    &e.from_file,
                    &e.to_package,
                    &e.to_file,
                    e.line,
                    &e.raw_target,
                    e.in_test,
                    e.type_only,
                ))
            });
            self.edges.extend(fresh.cloned());
            let fresh = graph.unresolved.iter().filter(|e| {
                missing.insert((
                    &e.from_package,
                    &e.from_file,
                    e.line,
                    &e.target,
                    e.external,
                    e.in_test,
                ))
            });
            self.unresolved.extend(fresh.cloned());
        }
    }
}

use std::path::Path;
impl ArchGraph {
    /// Remember the imports that comments accept, where `accepts` gets a rule with a
    /// file and a line.
    pub(crate) fn accept_imports(&mut self, accepts: impl Fn(&str, &Path, u32) -> bool) {
        let accepted = |rule: &str| {
            let edges = self.edges.iter().map(|edge| (&edge.from_file, edge.line));
            let libraries = self.unresolved.iter();
            let libraries = libraries.map(|item| (&item.from_file, item.line));
            edges
                .chain(libraries)
                .filter(|(file, line)| accepts(rule, file, *line))
                .map(|(file, line)| (file.clone(), line))
                .collect()
        };
        self.accepted_paths = accepted("forbidden_dependencies");
        self.accepted_cycle_imports = accepted("no_package_cycles");
        for projected in &mut self.projections {
            projected
                .graph
                .accepted_cycle_imports
                .clone_from(&self.accepted_cycle_imports);
            projected
                .graph
                .accepted_paths
                .clone_from(&self.accepted_paths);
        }
    }
}
