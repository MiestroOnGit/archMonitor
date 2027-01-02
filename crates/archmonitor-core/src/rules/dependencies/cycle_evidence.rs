//! Emit one shortest chain per component. Keep each reference location, even
//! when another reference between the same two nodes has a suppression.
use super::{cycles, shortest_cycle, DependencyView};
use crate::config::Severity;
use crate::report::{Finding, RelatedLocation};
use crate::rules::support::finding;
use std::hash::Hash;
use std::path::Path;

#[derive(Clone, Copy)]
struct Step<'a> {
    file: &'a Path,
    line: u32,
    severity: Severity,
}

pub(super) struct Evidence<'a, N> {
    open: DependencyView<N, Step<'a>>,
    accepted: Vec<(N, N, Step<'a>)>,
    id: &'static str,
    kind: &'static str,
    verb: &'static str,
}

impl<'a, N: Ord + Hash + Copy> Evidence<'a, N> {
    pub(super) fn new(id: &'static str, kind: &'static str, verb: &'static str) -> Self {
        Self {
            id,
            kind,
            verb,
            open: DependencyView::new(),
            accepted: vec![],
        }
    }

    pub(super) fn add(
        &mut self,
        from: N,
        to: N,
        file: &'a Path,
        line: u32,
        severity: Severity,
        accepted: bool,
    ) {
        let step = Step {
            file,
            line,
            severity,
        };
        if accepted {
            self.accepted.push((from, to, step));
        } else {
            self.open.entry(from).or_default().entry(to).or_insert(step);
        }
    }

    pub(super) fn findings(&self, name: impl Fn(N) -> String) -> Vec<Finding> {
        let mut findings = self.accepted_findings(&name);
        for mut group in cycles(&self.open) {
            group.sort();
            let mut path = shortest_cycle(&self.open, &group);
            path.push(path[0]);
            let step = self.open[&path[0]][&path[1]];
            let names: Vec<_> = path.iter().copied().map(&name).collect();
            let mut item =
                self.report(step, format!("{} cycle: {}", self.kind, names.join(" -> ")));
            item.related = path
                .windows(2)
                .map(|pair| {
                    let step = self.open[&pair[0]][&pair[1]];
                    RelatedLocation {
                        file: step.file.to_path_buf(),
                        line: Some(step.line),
                        message: format!("{} {}", self.verb, name(pair[1])),
                    }
                })
                .collect();
            item.dependencies = self.dependencies(&group, &name);
            findings.push(item);
        }
        findings
    }

    fn dependencies(&self, group: &[N], name: &impl Fn(N) -> String) -> Vec<String> {
        let mut result = vec![];
        for from in group {
            for to in self.open[from]
                .keys()
                .filter(|p| group.binary_search(p).is_ok())
            {
                result.push(format!("{} -> {}", name(*from), name(*to)));
            }
        }
        result
    }

    // A comment on a chain that never closes must still get an unused-comment note.
    fn accepted_findings(&self, name: &impl Fn(N) -> String) -> Vec<Finding> {
        if self.accepted.is_empty() {
            return vec![];
        }
        let mut all = self.open.clone();
        for &(from, to, step) in &self.accepted {
            all.entry(from).or_default().insert(to, step);
        }
        let groups = cycles(&all);
        self.accepted
            .iter()
            .filter(|(from, to, _)| groups.iter().any(|g| g.contains(from) && g.contains(to)))
            .map(|&(from, to, step)| {
                self.report(
                    step,
                    format!(
                        "reference on a {} cycle: {} -> {}",
                        self.kind,
                        name(from),
                        name(to)
                    ),
                )
            })
            .collect()
    }

    fn report(&self, step: Step<'_>, message: String) -> Finding {
        finding(
            self.id,
            step.severity,
            message,
            Some(step.file.to_path_buf()),
            Some(step.line),
            None,
            None,
        )
    }
}
