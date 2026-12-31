use crate::Site;
use serde::{Deserialize, Serialize};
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
    pub on_self: bool,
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

    /// A module named tests inside a file of production code.
    pub fn in_test_scope(scope: Option<&str>) -> bool {
        scope.is_some_and(|s| s.split('.').any(|name| matches!(name, "test" | "tests")))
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
