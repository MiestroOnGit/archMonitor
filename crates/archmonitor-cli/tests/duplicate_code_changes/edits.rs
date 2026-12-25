//! Edits of accepted copies, and new code beside them.

use super::*;

/// Another version of `code`, with a new line in place of every fifth one.
fn edited(code: &str) -> String {
    let lines = code.lines().enumerate();
    lines
        .map(|(at, line)| match at % 5 {
            4 => format!("other{at} = {at}\n"),
            _ => format!("{line}\n"),
        })
        .collect()
}

#[test]
fn accepted_code_makes_no_room_for_a_version_of_it() {
    let known = code("f", 200);
    for growth in ["", "baseline: { growth: any }\n"] {
        let project = Project::new();
        project.write_rules(&format!("{RULES}{growth}"));
        let file = |name: &str, new: &str| format!("{known}{}{new}", code(name, 60));
        project.write("b.py", &file("b", ""));
        project.write("c.py", &file("c", ""));
        project.run(&["baseline"]).success();
        project.commit();
        // Other code that is smaller fits the record by its size.
        for new in [edited(&known), code("new", 100), code("new", 200)] {
            for name in ["b", "c"] {
                project.write(&format!("{name}.py"), &file(name, &new));
            }
            project
                .run(&["check"])
                .code(1)
                .stdout(contains("1 error(s)"));
            project.run(&["check", "--base", "main"]).code(1);
        }
    }
}

#[test]
fn small_steps_do_not_add_up() {
    let whole = code("f", 400);
    let lines: Vec<&str> = whole.split_inclusive('\n').collect();
    let step = |project: &Project, count: usize| {
        for name in ["b.py", "c.py"] {
            project.write(name, &lines[..count].concat());
        }
    };
    // With the baseline written again after each step.
    let project = Project::new();
    step(&project, 30);
    project.run(&["baseline"]).success();
    project.commit();
    step(&project, 32);
    project.run(&["check"]).success();
    project.run(&["baseline"]).success();
    step(&project, 34);
    let check = project.run(&["check"]).code(1);
    check.stdout(contains("and the baseline accepted"));

    // With a commit after each step, and the first baseline.
    project.git(&["checkout", "-q", "archmonitor.baseline.json"]);
    step(&project, 32);
    project.run(&["check", "--base", "main"]).success();
    project.git(&["commit", "-q", "-a", "-m", "step"]);
    step(&project, 34);
    let check = project.run(&["check", "--base", "main"]).code(1);
    check.stdout(contains("before this change"));
}

#[test]
fn an_accepted_copy_may_fall_into_two() {
    let known = code("f", 120);
    let half = known.lines().count() / 2;
    let split = |name: &str| {
        let lines: Vec<&str> = known.split_inclusive('\n').collect();
        let (start, end) = lines.split_at(half);
        format!("{}{}{}", start.concat(), code(name, 90), end.concat())
    };
    let files = [("b.py", known.clone()), ("c.py", known.clone())];
    passes(&files, &[("b.py", split("b")), ("c.py", split("c"))]);
}

#[test]
fn the_message_names_only_some_of_many_files() {
    let project = Project::new();
    for n in 10..22 {
        project.write(&format!("m{n}.py"), TOTAL);
    }
    let check = project.run(&["check"]).code(1);
    let check = check.stdout(contains("src/m18.py, and 3 more file(s); the other"));
    check.stdout(contains("at src/m21.py:1 to line 6"));
}

#[test]
fn accepted_code_may_be_edited_alike_in_all_copies() {
    let copy = |name: &str| -> String {
        let fields = 0..24;
        fields
            .map(|n| format!("{name}.field{n} = source.field{n}\n"))
            .collect()
    };
    let files = [("b.py", copy("result")), ("c.py", copy("result"))];
    passes(
        &files,
        &[("b.py", copy("target")), ("c.py", copy("target"))],
    );
}

#[test]
fn two_accepted_blocks_may_become_one() {
    let (load, save) = (code("load", 100), code("save", 100));
    let apart = |name: &str| format!("{load}{}{save}", code(name, 90));
    let files = [("b.py", apart("b")), ("c.py", apart("c"))];
    let joined = |more: &str| format!("{load}{save}{more}");
    let change = [("b.py", joined("")), ("c.py", joined(""))];
    passes(&files, &change);
    // The records of both do not make room for more.
    let more = code("more", 50);
    let change = [("b.py", joined(&more)), ("c.py", joined(&more))];
    for check in check_change(&files, &change) {
        check.code(1);
    }
}

#[test]
fn a_third_copy_beside_an_accepted_one_is_new() {
    let names = |name: &str, count: usize| -> String {
        (0..count).map(|n| format!("{name}{n}\n")).collect()
    };
    let (h, q) = (names("h", 25), names("q", 30));
    let (t, s) = (names("t", 10), names("s", 28));
    let files = [
        ("b.py", format!("{h}{q}{t}{s}")),
        ("c.py", format!("{h}{q}{t}{}", names("c", 30))),
        ("a.py", format!("{s}{}", names("a", 30))),
    ];
    let more = format!("{q}{}{s}{}", names("own", 3), names("a", 30));
    for check in check_change(&files, &[("a.py", more)]) {
        check.code(1);
    }
}

#[test]
fn an_edit_may_break_up_one_of_the_copies() {
    let block =
        |from: usize, to: usize| -> String { (from..to).map(|n| format!("k{n}\n")).collect() };
    let whole = block(0, 60);
    let files = [
        ("b.py", format!("{whole}{}", block(3, 60))),
        ("c.py", whole.clone()),
    ];
    let broken = format!("{}{}{}", whole, block(30, 60), block(3, 30));
    passes(&files, &[("b.py", broken)]);
}
