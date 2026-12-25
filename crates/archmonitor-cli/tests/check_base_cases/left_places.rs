//! Files that move to a place with other settings, while the change edits the config.

use super::*;

const LEGACY: &str = "src/legacy/**";

fn small_functions() -> String {
    (0..24).map(|n| function(&format!("s{n}"), 3)).collect()
}

/// A config that lets the functions in `directory` have 100 lines.
fn with_override(directory: &str, limit: usize) -> String {
    config("").replace(": 10\n", &format!(": {limit}\n"))
        + &format!(
            "overrides:\n  - paths: [\"{directory}\"]\n    rules:\n      max_function_lines: 100\n"
        )
}

#[test]
fn a_raised_limit_hides_no_new_code_in_a_file_that_left_an_exempt_place() {
    let exclude = |limit: usize| {
        let settings = format!("exclude: [\"{LEGACY}\"]\n");
        config(&settings).replace(": 10\n", &format!(": {limit}\n"))
    };
    let small = small_functions();
    let old = function("old", 40) + &small;
    for config_with in [
        &(|limit| with_override(LEGACY, limit)) as &dyn Fn(usize) -> String,
        &exclude,
    ] {
        let files = [
            (CONFIG, &*config_with(10)),
            ("src/legacy/s.py", &old),
            ("src/a.py", "x = 1\n"),
        ];
        let repository = Repository::new(&files);
        repository.git(&["mv", "src/legacy/s.py", "src/s.py"]);
        repository.write(CONFIG, &config_with(50));
        repository.check().success();
        repository.write("src/s.py", &(old.clone() + &function("fresh", 40)));
        let message = "function fresh has 40 line(s); maximum is 10; the changed config accepts it";
        let is_alone = contains("1 error(s)");
        repository
            .check()
            .code(1)
            .stdout(contains(message).and(is_alone));
    }
}

#[test]
fn a_file_may_use_the_settings_of_a_renamed_directory_that_it_joins() {
    let small = small_functions();
    let files = [
        (CONFIG, &*with_override(LEGACY, 10)),
        ("src/legacy/a.py", &function("old", 60)),
        ("src/core/x.py", &small),
        ("src/core/y.py", "y = 1\n"),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "src/legacy", "src/old"]);
    repository.git(&["mv", "src/core/x.py", "src/old/x.py"]);
    repository.write(CONFIG, &with_override("src/old/**", 10));
    repository.write("src/old/x.py", &(small + &function("fresh", 40)));
    repository.check().success();
}

#[test]
fn code_that_moves_into_the_project_is_new_also_when_the_config_changes() {
    let old = function("old", 15);
    let files = [
        (CONFIG, &*config("")),
        ("src/a.py", "x = 1\n"),
        ("tools/b.py", &old),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "tools/b.py", "src/b.py"]);
    repository.write(CONFIG, &config("").replace(": 10\n", ": 12\n"));
    let is_new = contains("function old has 15 line(s)").and(contains(KNOWN).not());
    repository.check().code(1).stdout(is_new);
}
