//! Imports on a forbidden path that a comment accepts.

use super::imports::Import;
use super::paths::{End, Known, Paths};
use crate::config::Severity;
use crate::report::Finding;
use crate::rules::support::{finding, package_name};
use crate::rules::test_paths::InTestCode;
use archmonitor_plugin_api::{PackageId, UnresolvedDependency};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One finding for each import that a comment accepts and that is a part of a path.
/// It stands at the import, so the comment is in use.
pub(super) fn findings(paths: &Paths) -> Vec<Finding> {
    let imports = paths.imports;
    let mut libraries = paths.libraries.values().flatten();
    let has_accepted = imports.all.iter().any(|import| import.is_accepted)
        || libraries.any(|item| imports.is_accepted(&item.from_file, item.line));
    if !has_accepted {
        return Vec::new();
    }
    let rules = paths.rules.values();
    let skips: BTreeSet<bool> = rules.map(|rule| rule.params.skip_tests).collect();
    let mut found = BTreeMap::new();
    for skip_tests in skips {
        Accepted::new(paths, skip_tests).collect(&mut found);
    }
    let severity = paths.rules.values().map(|rule| rule.severity).next();
    let severity = severity.unwrap_or(Severity::Warn);
    let found = found.into_iter();
    found
        .map(|((file, line), package)| Finding {
            accepts_path: true,
            ..finding(
                imports.rule_id,
                severity,
                format!("a comment accepts the paths from {}", paths.pair.value.from),
                Some(file.to_path_buf()),
                Some(line),
                Some(package_name(imports.graph, package).to_string()),
                None,
            )
        })
        .collect()
}

type Places<'a> = BTreeMap<(&'a Path, u32), &'a PackageId>;

struct Accepted<'a, 'b, 'c> {
    paths: &'c Paths<'a, 'b>,
    skip_tests: bool,
    ends: Known<End<'b>>,
    /// Packages of `from` that get to each place.
    origins: Known<&'b PackageId>,
}

impl<'a, 'b, 'c> Accepted<'a, 'b, 'c> {
    fn new(paths: &'c Paths<'a, 'b>, skip_tests: bool) -> Self {
        let places = paths.imports.at.len();
        let mut accepted = Self {
            paths,
            skip_tests,
            ends: Known::new(0),
            origins: Known::new(places),
        };
        accepted.ends = paths.ends(&|import| accepted.counts(import), &|item| {
            accepted.library_counts(item)
        });
        accepted.find_origins();
        accepted
    }

    fn counts(&self, import: &Import) -> bool {
        !(self.skip_tests && import.in_test)
    }

    fn library_counts(&self, item: &UnresolvedDependency) -> bool {
        let imports = self.paths.imports;
        let package = item.from_package.as_ref();
        package.is_some_and(|package| !self.paths.rules.contains_key(package))
            && !(self.skip_tests && item.is_in_test_code(imports.graph, imports.policies))
    }

    fn is_start(&self, import: &Import) -> bool {
        let rule = self.paths.rules.get(&import.edge.from_package);
        rule.is_some_and(|rule| rule.params.skip_tests == self.skip_tests)
    }

    fn find_origins(&mut self) {
        let paths = self.paths;
        let all = &paths.imports.all;
        let goes_on = |import: &Import, origin: &PackageId| {
            !paths.is_forbidden(import) && import.to != *origin
        };
        let mut open: Vec<(usize, &'b PackageId)> = Vec::new();
        for import in all.iter().filter(|it| self.is_start(it) && self.counts(it)) {
            if goes_on(import, &import.from) {
                open.extend(import.targets.iter().map(|place| (*place, &import.from)));
            }
        }
        while let Some((place, origin)) = open.pop() {
            if self.ends.at(place).is_empty() || !self.origins.add(place, origin) {
                continue;
            }
            let next = paths.imports.at[place].iter().map(|index| &all[*index]);
            let next = next.filter(|it| !paths.is_covered(it) && self.counts(it));
            for import in next.filter(|import| goes_on(import, origin)) {
                open.extend(import.targets.iter().map(|place| (*place, origin)));
            }
        }
    }

    fn collect(&self, found: &mut Places<'a>) {
        let imports = self.paths.imports;
        let is_accepted = |import: &&Import<'a>| import.is_accepted && self.counts(import);
        for import in imports.all.iter().filter(is_accepted) {
            // What a package imports itself is no path.
            let is_path = self.is_start(import) && !self.paths.is_forbidden(import);
            if is_path && self.is_on_path(import, &[&import.from]) {
                add(found, import);
            }
        }
        for (place, items) in imports.at.iter().enumerate() {
            let items = items.iter().map(|index| &imports.all[*index]);
            let items = items.filter(|import| !self.paths.is_covered(import));
            let origins = self.origins.at(place);
            let items = items.filter(is_accepted);
            for import in items.filter(|import| self.is_on_path(import, origins)) {
                add(found, import);
            }
        }
        for (place, items) in &self.paths.libraries {
            let items = items.iter().filter(|item| self.library_counts(item));
            let items = items.filter(|_| !self.origins.at(*place).is_empty());
            for item in items.filter(|item| imports.is_accepted(&item.from_file, item.line)) {
                let package = item.from_package.as_ref();
                found.extend(package.map(|it| ((item.from_file.as_path(), item.line), it)));
            }
        }
    }

    /// Whether the import leads from one of `origins` to something else that is
    /// forbidden.
    fn is_on_path(&self, import: &Import, origins: &[&PackageId]) -> bool {
        let is_end_for = |origin: &PackageId| {
            if self.paths.is_forbidden(import) {
                return true;
            }
            let ends = import.targets.iter().flat_map(|place| self.ends.at(*place));
            ends.into_iter().any(|end| *end != Some(origin))
        };
        let mut origins = origins.iter();
        origins.any(|origin| import.to != **origin && is_end_for(origin))
    }
}

fn add<'a>(found: &mut Places<'a>, import: &Import<'a>) {
    let edge = import.edge;
    let place = (edge.from_file.as_path(), edge.line);
    found.insert(place, &edge.from_package);
}
