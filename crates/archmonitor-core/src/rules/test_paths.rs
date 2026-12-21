//! Recognize test files and directories by the globs of the config, or else by
//! the naming habits of each language.

use super::support::path_excluded;
use archmonitor_plugin_api::slash_path;
use std::path::Path;

const TEST_DIRS: &[&str] = &["test", "tests", "__tests__", "__mocks__"];

/// Suffixes of .NET test projects, which are named after what they test.
const TEST_PROJECT_SUFFIXES: &[&str] = &[".Test", ".Tests", ".UnitTests", ".IntegrationTests"];

/// Configured globs replace the naming habits.
pub(crate) fn is_test_path(path: &Path, globs: &[String]) -> bool {
    if globs.is_empty() {
        has_test_name(path)
    } else {
        path_excluded(path, globs)
    }
}

fn has_test_name(path: &Path) -> bool {
    let slash = slash_path(path);
    let mut segments = slash.split('/').filter(|part| !part.is_empty());
    segments.any(is_test_segment) || is_gradle_test_source_set(&slash) || is_test_file(path)
}

/// `src/integrationTest`, `src/androidTest`, `src/commonTest`.
fn is_gradle_test_source_set(slash: &str) -> bool {
    let parts: Vec<&str> = slash.split('/').collect();
    parts
        .windows(2)
        .any(|pair| pair[0] == "src" && pair[1].ends_with("Test"))
}

fn is_test_segment(segment: &str) -> bool {
    TEST_DIRS.contains(&segment)
        || TEST_PROJECT_SUFFIXES
            .iter()
            .any(|suffix| segment.ends_with(suffix))
}

fn is_test_file(path: &Path) -> bool {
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
            has_test_suffix(&stem) || starts_with_word(&stem, "Test") || stem.ends_with("_test")
        }
        // foo.test.ts and foo.spec.js: the marker is the last part of the stem.
        _ => {
            stem.ends_with(".test")
                || stem.ends_with(".spec")
                || stem.ends_with("_test")
                || stem.starts_with("test_")
                || has_test_suffix(&stem)
        }
    }
}

fn has_test_suffix(stem: &str) -> bool {
    ["Test", "Tests", "TestCase"]
        .iter()
        .any(|suffix| stem.ends_with(suffix))
}

/// `TestOrder` starts with the word `Test`. `Testimonial` does not.
fn starts_with_word(stem: &str, word: &str) -> bool {
    stem.strip_prefix(word)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|next| next.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::has_test_name;
    use std::path::Path;

    #[test]
    fn recognizes_test_names_of_each_language() {
        for path in [
            "src/test/java/App.java",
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
            assert!(has_test_name(Path::new(path)), "{path} is a test path");
        }
    }

    #[test]
    fn leaves_production_names_alone() {
        for path in [
            "src/latest.ts",
            "src/contest/app.py",
            "src/Testimonial.java",
            "src/test_support.rs",
            "src/spec.ts",
            "src/protest.py",
        ] {
            assert!(!has_test_name(Path::new(path)), "{path} is production");
        }
    }
}
