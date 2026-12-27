use serde::{Deserialize, Serialize};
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
