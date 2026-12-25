//! Records of functions that got shorter.

use super::*;

#[test]
fn a_new_method_does_not_use_the_record_of_one_that_got_shorter() {
    let project = Project::new("");
    project.write("src/a.py", &classes(&[("A", 20), ("B", 200)]));
    project.run(&["baseline"]).success();
    let shorter = classes(&[("A", 20), ("B", 8), ("New", 190)]);
    project.write("src/a.py", &shorter);
    let message = "function run has 190 line(s); maximum is 10\n";
    let accepts_the_other = contains("1 in the baseline");
    let check = project.run(&["check"]).code(1);
    check.stdout(contains(message).and(accepts_the_other));
}

#[test]
fn one_of_two_functions_with_a_name_may_get_another_one() {
    let project = Project::new("");
    project.write("src/a.py", &classes(&[("A", 20), ("A", 30)]));
    project.run(&["baseline"]).success();
    project.write("src/a.py", &classes(&[("A", 20), ("New", 30)]));
    project.run(&["check"]).success();
}

#[test]
fn a_name_may_read_like_the_rest_of_the_message() {
    let class = |class: &str, lines: usize| {
        let body = "    val x = 1\n".repeat(lines - 2);
        format!("class {class} {{\n  fun `it has a name`() {{\n{body}  }}\n}}\n")
    };
    let project = Project::new("");
    project.write("src/A.kt", &class("A", 200));
    project.run(&["baseline"]).success();
    let shorter = [class("A", 8), class("New", 190)].concat();
    project.write("src/A.kt", &shorter);
    let message = "function `it has a name` has 190 line(s); maximum is 10\n";
    project.run(&["check"]).code(1).stdout(contains(message));
}
