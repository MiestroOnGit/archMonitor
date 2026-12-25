//! Changes that move code to another root while other files stay where they were.

use super::moves::{move_files, LOOSENED};
use super::*;

#[test]
fn code_that_moves_into_a_new_root_keeps_its_findings() {
    // A project takes up a `src` layout. Its config and its README stay at the top.
    let long = function("big", 40);
    let flat = config("").replace("roots: [src]\n", "");
    let files = [(CONFIG, &*flat), ("README.md", "x"), ("pkg/big.py", &*long)];
    let repository = Repository::new(&files);
    move_files(&repository, &[("pkg/big.py", "src/pkg/big.py")]);
    repository.write(CONFIG, &config(""));
    repository.check().success().stdout(contains(KNOWN));
    // Only the new function is reported.
    repository.write("src/pkg/new.py", &function("fresh", 40));
    let new = contains("function fresh").and(contains("function big").not());
    repository.check().code(1).stdout(new.and(contains(KNOWN)));
}

#[test]
fn files_that_stay_in_the_old_root_do_not_hold_the_code_that_moved() {
    let long = function("big", 40);
    let rules = config("");
    for stays in [
        ("src/NOTES.md", "x"),
        ("src/tests/test_a.py", "assert True\n"),
    ] {
        let files = [
            (CONFIG, &*rules),
            ("src/a.py", ""),
            ("src/big.py", &*long),
            stays,
        ];
        let repository = Repository::new(&files);
        let moves = [("src/a.py", "lib/a.py"), ("src/big.py", "lib/big.py")];
        move_files(&repository, &moves);
        repository.write(CONFIG, &rules.replace("[src]", "[lib]"));
        repository.check().success().stdout(contains(KNOWN));
    }
}

#[test]
fn the_old_rules_count_for_a_part_of_a_root_that_moved() {
    let rules = config("");
    let files = [
        (CONFIG, &*rules),
        ("src/app/a.py", "x = 1\n"),
        ("src/tests/test_a.py", "assert True\n"),
    ];
    let repository = Repository::new(&files);
    move_files(&repository, &[("src/app/a.py", "lib/app/a.py")]);
    // The change raises the limit, too, and adds a function that the old one forbids.
    let loose = rules.replace("[src]", "[lib]").replace("10", "100");
    repository.write(CONFIG, &loose);
    repository.write("lib/app/new.py", &function("fresh", 40));
    let message = format!("function fresh has 40 line(s); maximum is 10; {LOOSENED}");
    repository.check().code(1).stdout(contains(message));
}
