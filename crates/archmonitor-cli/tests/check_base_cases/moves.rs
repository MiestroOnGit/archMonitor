//! Changes that move directories which the config names.

use super::*;

/// A repository in which `src` with a long function moves to `lib`.
fn moved(files: &[(&str, &str)], settings: &str) -> Repository {
    let mut all = vec![("src/a.py", ""), ("src/b.py", "")];
    all.extend(files);
    let rules = config(settings);
    all.push((CONFIG, &rules));
    let repository = Repository::new(&all);
    repository.write(CONFIG, &rules.replace("src", "lib"));
    repository
}

#[test]
fn excludes_and_nested_configs_move_with_their_root() {
    let long = function("load", 40);
    let repository = moved(&[("src/gen/a.py", &long)], "exclude: [src/gen]\n");
    repository.git(&["mv", "src", "lib"]);
    repository.check().success();
    let loose = "version: 1\nrules:\n  max_function_lines: 100\n";
    let nested = [
        ("src/pkg/archmonitor.yaml", loose),
        ("src/pkg/a.py", &*long),
    ];
    let repository = moved(&nested, "");
    repository.git(&["mv", "src", "lib"]);
    repository.check().success();
    // The old rules still count at the new place.
    repository.write("lib/pkg/archmonitor.yaml", &loose.replace("100", "200"));
    repository.write("lib/pkg/b.py", &function("new", 150));
    let message = "function new has 150 line(s); maximum is 100; the changed config accepts it";
    repository.check().code(1).stdout(contains(message));
}

#[test]
fn a_root_can_move_to_a_directory_that_was_there() {
    let long = function("load", 40);
    let files = [("lib/README.md", "x"), ("src/c.py", &*long)];
    let repository = moved(&files, "");
    for name in ["a.py", "b.py", "c.py"] {
        repository.git(&["mv", &format!("src/{name}"), &format!("lib/{name}")]);
    }
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn files_beside_a_moved_root_stay_outside_of_it() {
    let long = function("load", 40);
    // One file of the root goes to a directory that no config covers.
    let repository = moved(&[("tools/legacy.py", &long), ("src/c.py", &long)], "");
    repository.git(&["mv", "src", "lib"]);
    repository.git(&["mv", "lib/c.py", "tools/c.py"]);
    let check = repository.check();
    check.stdout(contains("legacy").not());
    // The root becomes a wider one.
    let rules = config("").replace("[src]", "[app/src]");
    let files = [
        (CONFIG, &*rules),
        ("app/src/a.py", &*long),
        ("app/tests/t.py", &*long),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "app/src/a.py", "app/a.py"]);
    repository.write(CONFIG, &config("").replace("[src]", "[app]"));
    let check = repository.check();
    check.stdout(contains("changed config accepts it").not());
}

pub(super) const LOOSENED: &str = "the changed config accepts it";

/// Move files as `git mv` does, also to a directory that is not there yet.
pub(super) fn move_files(repository: &Repository, pairs: &[(&str, &str)]) {
    for (old, new) in pairs {
        let parent = repository.path().join(new);
        fs::create_dir_all(parent.parent().unwrap()).unwrap();
        repository.git(&["mv", old, new]);
    }
}

#[test]
fn ignored_files_that_stay_behind_do_not_hold_a_root() {
    let long = function("load", 40);
    let files = [
        (".gitignore", "__pycache__/\n"),
        ("lib/README.md", "x"),
        ("src/c.py", &*long),
    ];
    let repository = moved(&files, "");
    repository.write("src/__pycache__/c.pyc", "x");
    move_files(
        &repository,
        &[("src/a.py", "lib/a.py"), ("src/c.py", "lib/c.py")],
    );
    fs::remove_file(repository.path().join("src/b.py")).unwrap();
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_file_that_leaves_a_root_does_not_take_it_along() {
    let files = [
        (CONFIG, &*config("")),
        ("src/a.py", ""),
        ("src/test_a.py", "assert True\n"),
    ];
    let repository = Repository::new(&files);
    move_files(&repository, &[("src/test_a.py", "tests/test_a.py")]);
    repository.write("tests/test_b.py", &function("test", 40));
    repository.write(CONFIG, &config("").replace("10", "11"));
    repository.check().success();
}

#[test]
fn a_pair_of_packages_keeps_its_names_when_a_file_moves() {
    let rule = |pairs: &str| {
        let rules = format!("forbidden_dependencies:\n    forbidden: [{pairs}]");
        config("").replace("max_function_lines: 10", &rules)
    };
    let pair = "{ from: src/api, to: src/db }";
    let bad = "import db.a\n";
    let files = |api: &'static str| {
        [
            ("src/api/a.py", api),
            ("src/api/b.py", "x = 'some text'\n"),
            ("src/db/a.py", ""),
            ("tools/c.py", "y = 'other text'\n"),
        ]
    };
    let repository = Repository::new(&[&files("")[..], &[(CONFIG, &rule(pair))]].concat());
    move_files(&repository, &[("src/api/b.py", "scripts/b.py")]);
    repository.write("src/api/a.py", bad);
    repository.write(CONFIG, &rule(""));
    repository.check().code(1).stdout(contains(LOOSENED));

    let repository = Repository::new(&[&files(bad)[..], &[(CONFIG, &rule(pair))]].concat());
    move_files(&repository, &[("tools/c.py", "src/api/c.py")]);
    let other = format!("{pair}, {{ from: src/db, to: src/web }}");
    repository.write(CONFIG, &rule(&other));
    repository.check().success();
}

#[test]
fn a_layer_stays_one_when_a_file_leaves_it() {
    let rules = |limit: u32| {
        let layers = "package_dependency_direction:\n    layers: [src/api, src/domain]";
        let limits = format!("{layers}\n  max_function_lines: {limit}");
        config("")
            .replace("[src]", "[src, lib]")
            .replace("max_function_lines: 10", &limits)
    };
    let repository = Repository::new(&[
        (CONFIG, &rules(10)),
        ("src/api/a.py", "import api.b\n"),
        ("src/api/b.py", "x = 'some text'\n"),
        ("src/domain/a.py", ""),
    ]);
    move_files(&repository, &[("src/api/b.py", "lib/api/b.py")]);
    repository.write("src/api/a.py", "import lib.api.b\n");
    repository.write(CONFIG, &rules(11));
    repository.check().success();
}

#[test]
fn a_root_that_moves_up_takes_only_its_own_directories_along() {
    let rules = config("");
    let long = function("load", 40);
    let repository = Repository::new(&[(CONFIG, &rules), ("src/pkg/a.py", &long)]);
    move_files(&repository, &[("src/pkg/a.py", "pkg/a.py")]);
    repository.write(CONFIG, &rules.replace("src", "pkg"));
    repository.write("scripts/release.py", &function("release", 40));
    repository.check().success().stdout(contains(KNOWN));
    // A new file beside the moved one is still judged by the old rules.
    repository.write("pkg/b.py", &function("new", 40));
    repository.write(CONFIG, &rules.replace("src", "pkg").replace("10", "50"));
    repository.check().code(1).stdout(contains(LOOSENED));
}

#[test]
fn a_file_that_was_beside_the_new_place_stays_outside() {
    let files = [
        ("src/c.py", &*function("load", 40)),
        ("lib/old_tool.py", &function("tool", 40)),
    ];
    let repository = moved(&files, "");
    let moves = [
        ("src/a.py", "lib/a.py"),
        ("src/b.py", "lib/b.py"),
        ("src/c.py", "lib/c.py"),
        ("lib/old_tool.py", "lib/tool.py"),
    ];
    move_files(&repository, &moves);
    repository.check().success();
}

#[test]
fn excludes_follow_directories_in_a_moved_root() {
    let long = function("made", 40);
    for exclude in ["src/generated", "**/src/generated/**"] {
        let files = [("src/generated/g.py", &*long), ("src/c.py", "x = 1\n")];
        let settings = format!("exclude: ['{exclude}']\n");
        let repository = moved(&files, &settings);
        repository.git(&["mv", "src", "lib"]);
        repository.git(&["mv", "lib/generated", "lib/made"]);
        let rules = config(&settings).replace("src", "lib");
        repository.write(CONFIG, &rules.replace("lib/generated", "lib/made"));
        repository.check().success();
    }
}

#[test]
fn excluded_configs_stay_excluded_when_their_root_moves() {
    let files = [
        ("src/fixtures/bad/archmonitor.yaml", "rulez: ["),
        ("src/fixtures/bad/a.py", ""),
        ("src/c.py", "x = 1\n"),
    ];
    let repository = moved(&files, "exclude: [src/fixtures]\n");
    repository.git(&["mv", "src", "lib"]);
    repository.check().success();
}

#[test]
fn rules_about_a_directory_above_a_moved_root_count() {
    let rule = "forbidden_dependencies:\n    forbidden: [{ from: frontend, to: backend }]";
    let rules = config("")
        .replace("[src]", "[frontend/src, backend]")
        .replace("max_function_lines: 10", rule);
    let repository = Repository::new(&[
        (CONFIG, &rules),
        ("frontend/src/a.py", "x = 'some text'\n"),
        ("backend/a.py", ""),
    ]);
    move_files(&repository, &[("frontend/src/a.py", "ui/src/a.py")]);
    let new = config("").replace("[src]", "[ui/src, backend]");
    repository.write(CONFIG, &new);
    repository.write("ui/src/b.py", "import backend.a\n");
    repository.check().code(1).stdout(contains(LOOSENED));
}

#[test]
fn a_project_can_move_its_code_into_a_new_root() {
    let without_roots = config("").replace("roots: [src]\n", "");
    let long = function("load", 40);
    // Some of these stay at the top, and beside the code that moves.
    for other in ["README.md", "setup.py", "pkg/README.md", "pkg/tests.py"] {
        let files = [
            (CONFIG, &*without_roots),
            (other, "x = 1\n"),
            ("pkg/api/a.py", &*long),
        ];
        let repository = Repository::new(&files);
        move_files(&repository, &[("pkg/api/a.py", "src/pkg/api/a.py")]);
        repository.write(CONFIG, &config(""));
        repository.check().success().stdout(contains(KNOWN));
        repository.write("src/pkg/api/b.py", &function("new", 40));
        let check = repository.check().code(1);
        check.stdout(contains("function new").and(contains(KNOWN)));
    }
}

#[test]
fn the_old_rules_follow_a_part_of_a_root() {
    let files = [
        (CONFIG, &*config("")),
        ("src/app/a.py", "x = 'some text'\n"),
        ("src/tests/a.py", "y = 'other text'\n"),
    ];
    let repository = Repository::new(&files);
    move_files(&repository, &[("src/app/a.py", "lib/app/a.py")]);
    repository.write(
        CONFIG,
        &config("").replace("src", "lib").replace("10", "100"),
    );
    repository.write("lib/app/new.py", &function("new", 40));
    repository.check().code(1).stdout(contains(LOOSENED));
}
