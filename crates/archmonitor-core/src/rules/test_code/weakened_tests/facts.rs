//! What the tests that a change touches say, on both sides, and what the rest of the code
//! has to do with them. Loading all tests of a large project would take far longer.

use crate::graph::{ArchGraph, Earlier};
use crate::policy::PolicyIndex;
use crate::rules::test_code::test_files;
use archmonitor_plugin_api::{slash_path, LanguageId, Strength, TestFact};
use archmonitor_queries::{Cell, Database, QueryError};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How many steps from a test to a helper count.
const MOST_STEPS: usize = 6;
/// A name that more helpers share does not tell which of them a test calls.
const MOST_PLACES: usize = 3;

type Test<'a> = (&'a LanguageId, &'a TestFact);

/// The part of both versions that the query looks at.
pub(super) struct Touched<'a> {
    before: Side<'a>,
    after: Side<'a>,
    moved: &'a HashMap<PathBuf, PathBuf>,
}

struct Side<'a> {
    name: &'static str,
    /// The tests and helpers of the touched files, and the helpers that they call in others.
    tests: Vec<Test<'a>>,
    /// The functions and types with a name that a test calls, each with its file.
    functions: Vec<(&'a str, &'a Path)>,
    test_files: HashSet<&'a Path>,
}

impl<'a> Touched<'a> {
    pub(super) fn between(
        earlier: &'a Earlier,
        after: &'a ArchGraph,
        policies: &PolicyIndex,
    ) -> Self {
        let before = &*earlier.graph;
        let moved = &earlier.renames;
        let place = |file: &'a Path| moved.get(file).map_or(file, PathBuf::as_path);
        let (old, new) = (by_file(before, place), by_file(after, |file| file));
        let files: BTreeSet<&Path> = old.keys().chain(new.keys()).copied().collect();
        let is_changed = |file: &&Path| match (old.get(file), new.get(file)) {
            (Some(old), Some(new)) => !are_same(old, new),
            _ => true,
        };
        let changed: HashSet<&Path> = files.into_iter().filter(is_changed).collect();

        let pick = |files: &BTreeMap<&'a Path, Vec<Test<'a>>>| -> Vec<Test<'a>> {
            let files = files.iter().filter(|(file, _)| changed.contains(*file));
            files.flat_map(|(_, tests)| tests.iter().copied()).collect()
        };
        let mut tests = [pick(&old), pick(&new)];
        let called: HashSet<&str> = calls(tests.iter().flatten().copied()).collect();
        let same = new.iter().filter(|(file, _)| !changed.contains(*file));
        let same: Vec<Test<'a>> = same.flat_map(|(_, tests)| tests.iter().copied()).collect();
        let test_files_after = test_files(after, policies);
        let in_test = |test: &&Test<'a>| is_in_test(test.1, &test_files_after);
        let same: Vec<Test<'a>> = same.iter().filter(in_test).copied().collect();
        let helpers = helpers(&same, called.clone());
        for side in &mut tests {
            side.extend(&helpers);
        }
        let named = |graph: &'a ArchGraph| {
            let functions = graph.functions.iter().map(|it| (&it.name, &it.file));
            let types = graph.types.values().map(|it| (&it.name, &it.file));
            let all = functions.chain(types);
            let all = all.map(|(name, file)| (last_name(name), file.as_path()));
            all.filter(|(name, _)| called.contains(name)).collect()
        };
        let [tests_before, tests_after] = tests;
        Self {
            before: Side {
                name: "before",
                tests: tests_before,
                functions: named(before),
                test_files: test_files(before, policies),
            },
            after: Side {
                name: "after",
                tests: tests_after,
                functions: named(after),
                test_files: test_files_after,
            },
            moved,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.before.tests.is_empty() && self.after.tests.is_empty()
    }

    /// The files of all tests that the query looks at.
    pub(super) fn files(&self) -> impl Iterator<Item = (&LanguageId, &Path)> {
        let tests = self.before.tests.iter().chain(&self.after.tests);
        tests.map(|(language, test)| (*language, test.file.as_path()))
    }

    /// Add the tables that the query reads.
    pub(super) fn add_to(&self, database: &mut Database) -> Result<(), QueryError> {
        self.add_tests(database)?;
        self.add_bodies(database)?;
        self.add_calls(database)?;
        let functions = self.sides().into_iter().flat_map(|side| {
            side.functions.iter().map(|(name, file)| {
                let in_test = side.test_files.contains(file);
                [Cell::Text(side.name), Cell::Text(name), Cell::Flag(in_test)]
            })
        });
        database.add_table("function", ["side", "name", "in_test"], functions)?;

        let moved = self.moved.iter();
        let moved: Vec<_> = moved
            .map(|(old, new)| [slash_path(old), slash_path(new)])
            .collect();
        let rows = moved.iter();
        let rows = rows.map(|[old, new]| [Cell::Text(old), Cell::Text(new)]);
        database.add_table("moved", ["before", "after"], rows)
    }

    fn sides(&self) -> [&Side<'a>; 2] {
        [&self.before, &self.after]
    }

    fn numbered(&self) -> impl Iterator<Item = (&Side<'a>, Cell<'static>, Test<'a>)> {
        self.sides().into_iter().flat_map(Side::numbered)
    }

    fn add_tests(&self, database: &mut Database) -> Result<(), QueryError> {
        let paths: HashMap<&Path, String> = self
            .files()
            .map(|(_, file)| (file, slash_path(file)))
            .collect();
        let tests = self.numbered().map(|(side, id, (language, test))| {
            [
                Cell::Text(side.name),
                id,
                Cell::Text(language.as_str()),
                Cell::Text(&test.name),
                Cell::Text(test.scope.as_deref().unwrap_or("")),
                Cell::Text(&paths[test.file.as_path()]),
                Cell::Number(test.line.into()),
                Cell::Flag(test.is_test),
                test.skipped.as_deref().map_or(Cell::Missing, Cell::Text),
                Cell::Flag(is_in_test(test, &side.test_files)),
            ]
        });
        let columns = [
            "side", "id", "language", "name", "scope", "file", "line", "is_test", "skipped",
            "in_test",
        ];
        database.add_table("test", columns, tests)
    }

    /// Where the tests stop, and what they assert.
    fn add_bodies(&self, database: &mut Database) -> Result<(), QueryError> {
        let stops = self.numbered().flat_map(|(side, id, (_, test))| {
            let stops = test.stops_when.iter();
            stops.map(move |condition| [Cell::Text(side.name), id, Cell::Text(condition)])
        });
        database.add_table("stop", ["side", "test", "condition"], stops)?;

        let assertions = self.numbered().flat_map(|(side, id, (_, test))| {
            test.assertions.iter().map(move |assertion| {
                [
                    Cell::Text(side.name),
                    id,
                    Cell::Number(assertion.line.into()),
                    Cell::Text(&assertion.text),
                    Cell::Text(match assertion.strength {
                        Strength::Constant => "constant",
                        Strength::Presence => "presence",
                        Strength::Value => "value",
                    }),
                ]
            })
        });
        let columns = ["side", "test", "line", "text", "strength"];
        database.add_table("assertion", columns, assertions)
    }

    fn add_calls(&self, database: &mut Database) -> Result<(), QueryError> {
        let calls = self.numbered().flat_map(|(side, id, (_, test))| {
            let calls = test.calls.iter();
            calls.map(move |name| [Cell::Text(side.name), id, Cell::Text(name)])
        });
        database.add_table("call", ["side", "test", "name"], calls)
    }
}

impl<'a> Side<'a> {
    fn numbered(&self) -> impl Iterator<Item = (&Self, Cell<'static>, Test<'a>)> {
        let tests = (0..).zip(&self.tests);
        tests.map(move |(id, test)| (self, Cell::Number(id), *test))
    }
}

/// The tests of each file, by the path that `place` gives it.
fn by_file<'a>(
    graph: &'a ArchGraph,
    place: impl Fn(&'a Path) -> &'a Path,
) -> BTreeMap<&'a Path, Vec<Test<'a>>> {
    let mut files: BTreeMap<&Path, Vec<Test<'_>>> = BTreeMap::new();
    for (language, tests) in &graph.tests {
        for test in tests {
            let file = files.entry(place(&test.file)).or_default();
            file.push((language, test));
        }
    }
    files
}

/// Whether two versions of a file have the same tests, on whatever lines.
fn are_same(old: &[Test<'_>], new: &[Test<'_>]) -> bool {
    let what = |(language, test): &Test<'_>| {
        let marks = (&test.name, &test.scope, test.is_test, &test.skipped);
        let body = (&test.stops_when, &test.calls);
        ((*language).clone(), format!("{marks:?} {body:?}"))
    };
    let assertions = |(_, test): &Test<'_>| {
        let assertions = test.assertions.iter();
        let assertions = assertions.map(|it| (it.text.clone(), it.strength));
        assertions.collect::<Vec<_>>()
    };
    old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(old, new)| what(old) == what(new) && assertions(old) == assertions(new))
}

fn calls<'a>(tests: impl IntoIterator<Item = Test<'a>>) -> impl Iterator<Item = &'a str> {
    let tests = tests.into_iter();
    tests.flat_map(|(_, test)| test.calls.iter().map(String::as_str))
}

/// The helpers in `tests` with one of these names, and those that they call in turn.
fn helpers<'a>(tests: &[Test<'a>], names: HashSet<&'a str>) -> Vec<Test<'a>> {
    let mut by_name: HashMap<&str, Vec<Test<'a>>> = HashMap::new();
    for test in tests {
        by_name.entry(&test.1.name).or_default().push(*test);
    }
    let mut found = Vec::new();
    let (mut seen, mut todo) = (names.clone(), names);
    for _ in 0..MOST_STEPS {
        let places = todo.iter().filter_map(|name| by_name.get(name));
        let places = places.filter(|places| places.len() <= MOST_PLACES);
        let mut new: Vec<Test<'a>> = places.flatten().copied().collect();
        new.retain(|(_, test)| !test.is_test);
        todo = calls(new.iter().copied())
            .filter(|name| !seen.contains(name))
            .collect();
        seen.extend(&todo);
        found.extend(new);
    }
    found.sort_by_key(|(_, test)| (&test.file, test.line, &test.name));
    found
}

/// A module `tests` in a file with other code is test code as well.
fn is_in_test(test: &TestFact, test_files: &HashSet<&Path>) -> bool {
    let mut scopes = test.scope.iter().flat_map(|scope| scope.split('.'));
    test.is_test
        || test_files.contains(test.file.as_path())
        || scopes.any(|name| matches!(name, "test" | "tests"))
}

/// `add` of `Cart.add`.
fn last_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}
