//! Recognize test code by its mark, and test files and directories by the globs
//! of the config, or else by the naming habits of each language.

use crate::graph::{ArchGraph, GraphFile, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedPolicy};
use crate::rules::support::path_excluded;
use crate::scope::Scoped;
use archmonitor_plugin_api::{slash_path, LanguageId, PackageId, UnresolvedDependency};
use std::collections::HashSet;
use std::path::Path;

/// The rule whose `test_paths` setting says what a test file is.
const TEST_PATHS_RULE: &str = "no_production_depends_on_test";

const TEST_DIRS: &[&str] = &["test", "tests", "__tests__", "__mocks__"];

/// Suffixes of .NET test projects, which are named after what they test.
const TEST_PROJECT_SUFFIXES: &[&str] = &[".Test", ".Tests", ".UnitTests", ".IntegrationTests"];

/// Whether an import is in test code, so its package does not need it to run.
pub(crate) trait InTestCode {
    fn is_in_test_code(&self, graph: &ArchGraph, policies: &PolicyIndex) -> bool;
}

impl InTestCode for ResolvedEdge {
    fn is_in_test_code(&self, graph: &ArchGraph, policies: &PolicyIndex) -> bool {
        self.in_test || is_test_file(graph, policies, &self.from_package, &self.from_file)
    }
}

impl InTestCode for UnresolvedDependency {
    fn is_in_test_code(&self, graph: &ArchGraph, policies: &PolicyIndex) -> bool {
        let is_test = |id| is_test_file(graph, policies, id, &self.from_file);
        self.in_test || self.from_package.as_ref().is_some_and(is_test)
    }
}

/// `test_paths` of `no_production_depends_on_test` names the test files for every
/// rule, also when that rule is off.
fn is_test_file(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    package: &PackageId,
    file: &Path,
) -> bool {
    let policy = graph.packages.get(package);
    policy.is_some_and(|package| is_test_file_of(&policies.for_package(package), file))
}

/// Whether `file` holds tests, in a package that `policy` applies to.
pub(crate) fn is_test_file_of(policy: &ResolvedPolicy, file: &Path) -> bool {
    let rule = policy.rule(TEST_PATHS_RULE);
    rule.is_some_and(|rule| is_test_path(file, &rule.params.test_paths))
}

/// Like `is_test_file`, for a file that no import leads to.
pub(crate) fn is_test_file_at(policies: &PolicyIndex, language: &LanguageId, file: &Path) -> bool {
    is_test_file_of(&policies.for_language_path(language, file), file)
}

/// The files that hold tests, by their path or because only a test build compiles them.
pub(crate) fn test_files<'a>(graph: &'a ArchGraph, policies: &PolicyIndex) -> HashSet<&'a Path> {
    let is_test = |file: &&GraphFile| {
        let marked = (file.language.clone(), file.path.clone());
        graph.test_files.contains(&marked) || is_test_file_at(policies, &file.language, &file.path)
    };
    let files = graph.files.iter().filter(is_test);
    files.map(|file| file.path.as_path()).collect()
}

/// Configured globs replace the naming habits.
pub(super) fn is_test_path(path: &Path, globs: &Scoped<Vec<String>>) -> bool {
    if globs.value.is_empty() {
        path_is_named_like_a_test(path)
    } else {
        path_excluded(path, globs)
    }
}

fn path_is_named_like_a_test(path: &Path) -> bool {
    let slash = slash_path(path);
    let mut segments = slash.split('/').filter(|part| !part.is_empty());
    segments.any(directory_is_named_for_tests)
        || is_gradle_test_source_set(&slash)
        || file_is_named_like_a_test(path)
}

/// `src/integrationTest`, `src/androidTest`, `src/commonTest`.
fn is_gradle_test_source_set(slash: &str) -> bool {
    let parts: Vec<&str> = slash.split('/').collect();
    let jvm = slash.ends_with(".java") || slash.ends_with(".kt");
    parts.windows(2).any(|pair| {
        pair[0] == "src" && (pair[1].ends_with("Test") || (jvm && pair[1] == "testFixtures"))
    })
}

fn directory_is_named_for_tests(segment: &str) -> bool {
    TEST_DIRS.contains(&segment)
        || TEST_PROJECT_SUFFIXES
            .iter()
            .any(|suffix| segment.ends_with(suffix))
}

fn file_is_named_like_a_test(path: &Path) -> bool {
    let text = |part: Option<&std::ffi::OsStr>| {
        part.and_then(|part| part.to_str())
            .unwrap_or("")
            .to_string()
    };
    let stem = text(path.file_stem());
    match text(path.extension()).as_str() {
        // `test_support.rs` is often a `#[cfg(test)]` module next to the code
        // that declares it, so only the shared suffix counts.
        "rs" => stem.ends_with("_test"),
        "py" => stem.starts_with("test_") || stem.ends_with("_test") || stem == "conftest",
        "java" | "kt" | "cs" => {
            last_camel_case_word_is_test(&stem)
                || first_camel_case_word_is(&stem, "Test")
                || stem.ends_with("_test")
        }
        // foo.test.ts and foo.spec.js: the marker is the last part of the stem.
        _ => {
            stem.ends_with(".test")
                || stem.ends_with(".spec")
                || stem.ends_with("_test")
                || stem.starts_with("test_")
                || last_camel_case_word_is_test(&stem)
        }
    }
}

fn last_camel_case_word_is_test(stem: &str) -> bool {
    ["Test", "Tests", "TestCase"]
        .iter()
        .any(|suffix| stem.ends_with(suffix))
}

/// The first word of `TestOrder` is `Test`. The first word of `Testimonial` is not.
fn first_camel_case_word_is(stem: &str, word: &str) -> bool {
    stem.strip_prefix(word)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|next| next.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::path_is_named_like_a_test;
    use std::path::Path;

    #[test]
    fn recognizes_test_names_of_each_language() {
        for path in [
            "src/test/java/App.java",
            "app/src/testFixtures/java/Fixtures.java",
            "src/testFixtures/kotlin/Helper.kt",
            "web/__tests__/app.ts",
            "src/user.test.ts",
            "src/user.spec.jsx",
            "pkg/test_store.py",
            "pkg/store_test.py",
            "pkg/conftest.py",
            "src/OrderTest.java",
            "src/TestOrder.java",
            "src/OrderTests.cs",
            "Shop.Tests/Fixtures.cs",
            "store/store_test.go",
            "native/test_store.c",
            "app/src/androidTest/kotlin/Fixtures.kt",
        ] {
            assert!(
                path_is_named_like_a_test(Path::new(path)),
                "{path} is a test path"
            );
        }
    }

    #[test]
    fn leaves_production_names_alone() {
        for path in [
            "src/latest.ts",
            "src/testFixtures/Helper.cs",
            "src/StoreIT.java",
            "src/main/testFixtures/Helper.java",
            "src/contest/app.py",
            "src/Testimonial.java",
            "src/test_support.rs",
            "src/spec.ts",
            "src/protest.py",
        ] {
            assert!(
                !path_is_named_like_a_test(Path::new(path)),
                "{path} is production"
            );
        }
    }
}
