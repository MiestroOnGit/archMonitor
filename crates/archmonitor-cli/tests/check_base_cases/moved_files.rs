//! Files that leave a directory which stays, and directories that get another name.

use super::moves::{move_files, LOOSENED};
use super::*;

const LOOSE: &str = "version: 1\nrules:\n  max_function_lines: 50\n";

#[test]
fn a_file_that_leaves_its_directory_keeps_the_settings_for_it() {
    let long = function("load", 40);
    let own_exclude = |path: &str| {
        let rule = format!("max_function_lines: {{ max: 10, exclude: ['{path}'] }}");
        config("").replace("max_function_lines: 10", &rule)
    };
    let loose = |path: &str| {
        let rules = "rules: { max_function_lines: 100 }";
        config(&format!(
            "overrides:\n  - {{ paths: ['{path}'], {rules} }}\n"
        ))
    };
    let excludes = |path: &str| config(&format!("exclude: ['{path}']\n"));
    let settings: [&dyn Fn(&str) -> String; 3] = [&own_exclude, &loose, &excludes];
    for rules in settings {
        // Beside other code in the root, and in a directory of its own.
        for (old, new, pattern) in [
            ("src/gen_b.py", "lib/gen_b.py", "gen_*.py"),
            ("src/old/b.py", "lib/old/b.py", "old/**"),
            ("src/old/b.py", "src/new/c.py", "old/**"),
        ] {
            let files = [
                (CONFIG, &*rules(&format!("src/{pattern}"))),
                ("src/a.py", "x = 'some text'\n"),
                (old, &long),
                ("src/old/stay.py", "y = 'other text'\n"),
                ("src/stay.py", "z = 'more text'\n"),
            ];
            let repository = Repository::new(&files);
            move_files(&repository, &[("src/a.py", "lib/a.py"), (old, new)]);
            let covered = [&format!("src/{pattern}"), new].join("', '");
            let now = rules(&covered).replace("[src]", "[lib, src]");
            repository.write(CONFIG, &now);
            repository.check().success();
            // Another file beside it does not get them.
            let beside = new.replace(".py", "_new.py");
            repository.write(&beside, &function("fresh", 40));
            let all = now.replace(new, new.rsplit_once('/').unwrap().0);
            repository.write(CONFIG, &all);
            repository.check().code(1).stdout(contains(LOOSENED));
        }
    }
}

#[test]
fn a_file_that_leaves_its_directory_keeps_the_config_in_it() {
    let files = [
        (CONFIG, &*config("")),
        ("src/old/archmonitor.yaml", LOOSE),
        ("src/old/a.py", &function("load", 40)),
        ("src/old/stay.py", "y = 'other text'\n"),
    ];
    let repository = Repository::new(&files);
    move_files(&repository, &[("src/old/a.py", "lib/old/a.py")]);
    repository.write("lib/old/archmonitor.yaml", LOOSE);
    repository.write(CONFIG, &config("").replace("[src]", "[lib, src]"));
    repository.check().success();
    // Under its old rules it may not grow beyond them.
    repository.write("lib/old/a.py", &function("load", 60));
    repository.write("lib/old/archmonitor.yaml", &LOOSE.replace("50", "200"));
    repository.check().code(1).stdout(contains(LOOSENED));
}

#[test]
fn a_directory_can_move_under_another_name() {
    let long = function("load", 40);
    let files = [
        (CONFIG, &*config("").replace("[src]", "[src, pkg]")),
        ("src/a.py", ""),
        ("pkg/big.py", &*long),
        ("pkg/k.py", "x = 'some text'\n"),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "pkg", "src/b"]);
    repository.write(CONFIG, &config(""));
    repository.check().success().stdout(contains(KNOWN));

    let files = [
        (CONFIG, &*config("")),
        ("src/b/m.py", &function("known", 8)),
        ("src/b/n.py", "x = 'some text'\n"),
        ("src/keep.py", ""),
    ];
    let repository = Repository::new(&files);
    move_files(
        &repository,
        &[("src/b/m.py", "lib/a/m.py"), ("src/b/n.py", "lib/a/n.py")],
    );
    let loose = config("")
        .replace("[src]", "[src, lib]")
        .replace("10", "100");
    repository.write(CONFIG, &loose);
    let both = function("known", 8) + &function("fresh", 15);
    repository.write("lib/a/m.py", &both);
    repository.check().code(1).stdout(contains(LOOSENED));
    repository.write("lib/a/m.py", &function("known", 8));
    repository.write("lib/a/new.py", &function("fresh", 15));
    repository.check().code(1).stdout(contains(LOOSENED));
}

#[test]
fn a_new_file_counts_where_the_code_was_and_where_it_went() {
    for stays in ["src/notes.md", "src/tests/test_a.py"] {
        for new in ["src/new.py", "lib/new.py"] {
            let files = [
                (CONFIG, &*config("")),
                ("src/a.py", "x = 'some text'\n"),
                ("src/b.py", "y = 'other text'\n"),
                (stays, "assert True\n"),
            ];
            let repository = Repository::new(&files);
            let moves = [("src/a.py", "lib/a.py"), ("src/b.py", "lib/b.py")];
            move_files(&repository, &moves);
            let loose = config("")
                .replace("[src]", "[lib, src]")
                .replace("10", "100");
            repository.write(CONFIG, &loose);
            repository.write(new, &function("fresh", 40));
            repository.check().code(1).stdout(contains(LOOSENED));
        }
    }
}

#[test]
fn new_code_in_a_moved_file_may_do_what_its_new_place_allows() {
    let strict = "overrides:\n  - { paths: ['src/strict/**'], rules: { max_function_lines: 5 } }\n";
    let known = function("known", 4) + &function("other", 3);
    for (new, limit) in [("src/s.py", "11"), ("lib/s.py", "11")] {
        let files = [
            (CONFIG, &*config(strict).replace("[src]", "[src, lib]")),
            ("src/strict/s.py", &known),
            ("src/strict/stay.py", "x = 'some text'\n"),
            ("lib/stay.py", "y = 'other text'\n"),
        ];
        let repository = Repository::new(&files);
        move_files(&repository, &[("src/strict/s.py", new)]);
        repository.write(new, &format!("{known}{}", function("six", 6)));
        repository.write(CONFIG, &files[0].1.replace("10", limit));
        repository.check().success();
        // It may not do what neither of them allows.
        repository.write(new, &format!("{known}{}", function("fresh", 12)));
        repository.write(CONFIG, &files[0].1.replace("10", "50"));
        repository.check().code(1).stdout(contains(LOOSENED));
    }
}

#[test]
fn a_file_from_elsewhere_does_not_get_the_settings_of_a_moved_directory() {
    let rules = |roots: &str, path: &str| {
        let strict = format!("  - {{ paths: ['{path}'], rules: {{ max_function_lines: 5 }} }}\n");
        config(&format!("overrides:\n{strict}")).replace("[src]", roots)
    };
    let nested = "version: 1\nrules:\n  max_function_lines: 5\n";
    for has_config in [false, true] {
        let covered = if has_config { "none/**" } else { "pkg/c/**" };
        let mut files = vec![
            (CONFIG, rules("[src, pkg]", covered)),
            ("pkg/c/m4.py", function("four", 4)),
            ("pkg/k.py", "x = 'some text'\n".to_string()),
            ("src/a/m2.py", function("eight", 8)),
            ("src/k.py", "y = 'other text'\n".to_string()),
        ];
        if has_config {
            files.push(("pkg/c/archmonitor.yaml", nested.to_string()));
        }
        let files: Vec<_> = files.iter().map(|(path, text)| (*path, &**text)).collect();
        let repository = Repository::new(&files);
        repository.git(&["mv", "pkg/c", "lib"]);
        if has_config {
            repository.git(&["rm", "-q", "-f", "lib/archmonitor.yaml"]);
        }
        move_files(&repository, &[("src/a/m2.py", "lib/core/m2.py")]);
        repository.write(CONFIG, &rules("[lib, src, pkg]", "lib/m4.py"));
        repository.check().success();
    }
}

#[test]
fn a_new_file_counts_beside_the_only_one_with_another_name() {
    let files = [(CONFIG, &*config("")), ("src/big.py", &function("load", 9))];
    let repository = Repository::new(&files);
    move_files(&repository, &[("src/big.py", "lib/large.py")]);
    let loose = config("").replace("[src]", "[lib]").replace("10", "100");
    repository.write(CONFIG, &loose);
    repository.check().success();
    repository.write("lib/new.py", &function("fresh", 40));
    repository.check().code(1).stdout(contains(LOOSENED));
}
