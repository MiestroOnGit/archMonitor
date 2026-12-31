//! Match direct calls against the declarations of one revision. A joint index
//! can link a test to a helper written in another language of the project.
use super::{ArchGraph, LanguageFrontend, PolicyIndex, SourceFile, SourceLinks};
use crate::graph::GraphFunction;
use archmonitor_plugin_api::{LanguageId, Site, TestFact};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(super) struct TestCalls<'a> {
    files: HashMap<&'a Path, &'a SourceFile>,
    frontends: &'a [&'a dyn LanguageFrontend],
    links: &'a dyn SourceLinks,
    declarations: HashMap<Site, Option<&'a GraphFunction>>,
    members: HashSet<(&'a Path, &'a str, &'a str)>,
    test_files: HashSet<&'a Path>,
    helpers: Helpers<'a>,
}

#[derive(Default)]
struct Helpers<'a> {
    loaded: HashSet<Site>,
    read: HashSet<&'a Path>,
    bodies: HashMap<Site, TestFact>,
    pending: Vec<(LanguageId, TestFact)>,
}

impl<'a> TestCalls<'a> {
    pub fn resolve(
        graph: &mut ArchGraph,
        files: &[SourceFile],
        frontends: &[&dyn LanguageFrontend],
        policies: &PolicyIndex,
        links: &dyn SourceLinks,
    ) {
        if graph.tests.values().all(Vec::is_empty) {
            return;
        }
        let mut tests = std::mem::take(&mut graph.tests);
        let mut calls = TestCalls {
            files: files
                .iter()
                .map(|f| (f.relative_path.as_path(), f))
                .collect(),
            test_files: crate::rules::test_files(graph, policies),
            frontends,
            links,
            declarations: HashMap::new(),
            members: HashSet::new(),
            helpers: Helpers::default(),
        };
        for function in &graph.functions {
            calls.declare(function);
        }
        for test in tests.values().flatten() {
            if let Some(span) = &test.declaration {
                calls
                    .helpers
                    .loaded
                    .insert(Site::new(&test.file, span.clone()));
            }
        }
        for (language, group) in &mut tests {
            for test in group {
                calls.link(language, test);
            }
        }
        while let Some((language, mut test)) = calls.helpers.pending.pop() {
            calls.link(&language, &mut test);
            tests.entry(language).or_default().push(test);
        }
        graph.tests = tests;
    }

    fn declare(&mut self, function: &'a GraphFunction) {
        let Some((range, _)) = &function.declaration else {
            return;
        };
        let site = Site::new(&function.file, range.clone());
        if !self.original(&site, &function.name) {
            return;
        }
        self.declarations
            .entry(site)
            .and_modify(|slot| *slot = None)
            .or_insert(Some(function));
        if let Some(scope) = &function.scope {
            self.members.insert((&function.file, scope, &function.name));
        }
    }

    fn in_test(&self, file: &Path, scope: Option<&str>) -> bool {
        self.test_files.contains(file) || TestFact::in_test_scope(scope)
    }

    fn original(&self, site: &Site, name: &str) -> bool {
        self.files
            .get(site.file.as_path())
            .and_then(|f| f.contents.get(site.bytes.clone()))
            == Some(name)
    }

    fn link(&mut self, language: &LanguageId, test: &mut TestFact) {
        if !test.is_test && !self.in_test(&test.file, test.scope.as_deref()) {
            return;
        }
        for call in &mut test.call_sites {
            let site = Site::new(&test.file, call.bytes.clone());
            if !self.original(&site, &call.name) {
                continue;
            }
            let local = call.on_self
                && test.scope.as_deref().is_some_and(|scope| {
                    self.members
                        .contains(&(test.file.as_path(), scope, call.name.as_str()))
                });
            let Some(target) = self.links.test_target(&site, local) else {
                continue;
            };
            if self.accept(language, &target) {
                call.target = Some(target);
            } else {
                use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse};
                let req = LinkRequest::new(
                    &site,
                    LinkUse::Test,
                    LinkQuestion::Definition,
                    local || self.declarations.contains_key(&target),
                );
                self.links.finish(req, false);
            }
        }
    }

    fn accept(&mut self, language: &LanguageId, target: &Site) -> bool {
        let Some(&Some(function)) = self.declarations.get(target) else {
            return false;
        };
        if !compatible(language, &function.language) {
            return false;
        }
        if !self.in_test(&function.file, function.scope.as_deref())
            || self.helpers.loaded.contains(target)
        {
            return true;
        }
        let file = self.files[function.file.as_path()];
        if self.helpers.read.insert(&function.file) {
            let frontend = self.frontends.iter().find(|f| f.id() == file.language);
            if let Some(tests) = frontend.and_then(|f| f.helper_bodies(file)) {
                self.helpers.cache(file, tests);
            }
        }
        let Some(test) = self.helpers.bodies.remove(target) else {
            return false;
        };
        self.helpers.loaded.insert(target.clone());
        self.helpers.pending.push((function.language.clone(), test));
        true
    }
}

impl Helpers<'_> {
    fn cache(&mut self, file: &SourceFile, tests: Vec<TestFact>) {
        for test in tests {
            let Some(bytes) = &test.declaration else {
                continue;
            };
            if !test.is_test
                && test.file == file.relative_path
                && file.contents.get(bytes.clone()) == Some(&test.name)
            {
                self.bodies
                    .insert(Site::new(&test.file, bytes.clone()), test);
            }
        }
    }
}

fn compatible(a: &LanguageId, b: &LanguageId) -> bool {
    let pair = (a.min(b).as_str(), a.max(b).as_str());
    a == b
        || matches!(
            pair,
            ("javascript", "typescript") | ("java", "kotlin") | ("c", "cpp")
        )
}
