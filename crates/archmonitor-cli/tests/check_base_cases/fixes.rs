//! What the check says to do about a finding that the change hides.

use super::*;

const LONG: &str = "function load has 40 line(s); maximum is 10";

/// A change that adds a function that is too long.
fn long_function(before: &str) -> Repository {
    let repository = Repository::new(&[(CONFIG, &config("")), ("src/a.py", "")]);
    let text = format!("{before}{}", function("load", 40));
    repository.write("src/a.py", &text);
    repository
}

#[test]
fn a_finding_that_the_change_hides_says_how_to_undo_that() {
    let repository = long_function(COMMENT);
    let ignored =
        format!("{LONG}; a new comment accepts it\n  fix: Remove the new ignore comment.\n");
    repository.check().code(1).stdout(contains(ignored));

    let repository = long_function("");
    repository.write(CONFIG, &config("").replace("10", "50"));
    let loosened = format!(
        "{LONG}; the changed config accepts it\n  \
         fix: Take back what this change does to the config or the baseline.\n"
    );
    repository.check().code(1).stdout(contains(loosened));
}

#[test]
fn a_finding_about_the_code_names_no_fix() {
    let output = contains(LONG).and(contains("fix:").not());
    long_function("").check().code(1).stdout(output);
}
