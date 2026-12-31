use crate::{FunctionFact, Site, SourceFile, SourceLinks};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

/// A test, or a function of test code that tests may call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestFact {
    /// The name of the function, or the label of a test such as `it("adds", …)`.
    pub name: String,
    /// The names of the types, functions, and suites around it.
    #[serde(default)]
    pub scope: Option<String>,
    pub file: PathBuf,
    pub line: u32,
    /// False for a helper that is no test by itself.
    pub is_test: bool,
    /// What keeps it from running, as written, such as `#[ignore]`.
    #[serde(default)]
    pub skipped: Option<String>,
    /// The conditions under which it stops before its end, as written.
    #[serde(default)]
    pub stops_when: Vec<String>,
    #[serde(default)]
    pub assertions: Vec<AssertionFact>,
    /// The names of the functions that it calls, without those that assert.
    #[serde(default)]
    pub calls: Vec<String>,
    /// Native parser evidence only. JSON plugins retain the name-based path.
    #[serde(skip)]
    pub declaration: Option<Range<usize>>,
    #[serde(skip)]
    pub call_sites: Vec<TestCall>,
}

/// A single occurrence before the spelling list is deduplicated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCall {
    pub name: String,
    pub bytes: Range<usize>,
    pub target: Option<Site>,
    /// A project helper such as `verify` can look like a library assertion.
    pub assertion: Option<usize>,
    on_self: bool,
}

impl TestFact {
    pub fn add_call_site(
        &mut self,
        name: String,
        bytes: Range<usize>,
        assertion: Option<usize>,
        on_self: bool,
    ) {
        self.call_sites.push(TestCall {
            name,
            bytes,
            assertion,
            on_self,
            target: None,
        });
    }

    /// Accept only a concrete declaration the native parser also found. A same-name
    /// function elsewhere in the project is no reason to require a local answer.
    pub fn resolve_project(
        tests: &mut Option<Vec<Self>>,
        functions: &[FunctionFact],
        files: &[SourceFile],
        links: &dyn SourceLinks,
    ) {
        let Some(tests) = tests else { return };
        let sources: HashMap<_, _> = files
            .iter()
            .filter(|f| {
                !matches!(
                    f.relative_path.extension().and_then(|e| e.to_str()),
                    Some("vue" | "svelte")
                )
            })
            .map(|f| (&f.relative_path, f.contents.as_str()))
            .collect();
        let original = |path: &PathBuf, range: &Range<usize>, name: &str| {
            sources
                .get(path)
                .and_then(|source| source.get(range.clone()))
                == Some(name)
        };
        let mut declarations = HashSet::new();
        let mut members = HashSet::new();
        for function in functions {
            let Some((range, _)) = &function.declaration else {
                continue;
            };
            if !original(&function.file, range, &function.name) {
                continue;
            }
            declarations.insert((&function.file, range));
            if let Some(scope) = function.scope.as_deref() {
                members.insert((&function.file, scope, function.name.as_str()));
            }
        }
        let resolve = |file: &PathBuf, scope: Option<&str>, call: &TestCall| {
            if !original(file, &call.bytes, &call.name) {
                return None;
            }
            let site = Site::new(file, call.bytes.clone());
            let local = call.on_self
                && scope.is_some_and(|scope| members.contains(&(file, scope, call.name.as_str())));
            let target = links.test_target(&site, local)?;
            if !declarations.contains(&(&target.file, &target.bytes)) {
                links.rejected(&site);
                return None;
            }
            Some(target)
        };
        for test in tests.iter_mut() {
            for call in &mut test.call_sites {
                call.target = resolve(&test.file, test.scope.as_deref(), call);
            }
        }
        Self::include_empty_targets(tests, functions);
    }

    // The test reader skips files with no testing words. Restore a linked
    // declaration only when its body is provably empty. A forwarding helper
    // can have no testing words and still reach another assertion.
    fn include_empty_targets(tests: &mut Vec<Self>, functions: &[FunctionFact]) {
        let read: HashSet<_> = tests.iter().map(|test| &test.file).collect();
        let targets: HashSet<_> = tests
            .iter()
            .flat_map(|test| &test.call_sites)
            .filter_map(|call| call.target.as_ref())
            .filter(|target| !read.contains(&target.file))
            .map(|target| (&target.file, &target.bytes))
            .collect();
        let mut empty = Vec::new();
        for function in functions.iter().filter(|f| f.empty_body) {
            let Some((span, _)) = &function.declaration else {
                continue;
            };
            if targets.contains(&(&function.file, span)) {
                empty.push(Self {
                    name: function.name.clone(),
                    scope: function.scope.clone(),
                    file: function.file.clone(),
                    line: function.line,
                    is_test: false,
                    skipped: None,
                    stops_when: Vec::new(),
                    assertions: Vec::new(),
                    calls: Vec::new(),
                    declaration: Some(span.clone()),
                    call_sites: Vec::new(),
                });
            }
        }
        tests.extend(empty);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssertionFact {
    pub line: u32,
    /// The assertion without its spaces and line breaks.
    pub text: String,
    pub strength: Strength,
}

/// What an assertion rules out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    /// Nothing, as with `assert!(true)`.
    Constant,
    /// It looks for the presence or the kind of a value, as `toBeDefined` does.
    Presence,
    /// It compares a value.
    Value,
}
