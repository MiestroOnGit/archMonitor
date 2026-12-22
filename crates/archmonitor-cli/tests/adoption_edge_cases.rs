//! Baselines and suppression comments must not accept more than they say.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

struct Project(TempDir);

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let project = Self(TempDir::new().unwrap());
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path()).args(args).assert()
    }
}

#[test]
fn every_config_has_its_own_baseline() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {max_lines_per_file: 2}\n",
        ),
        (
            "strict.yaml",
            "severity: error\nrules: {max_lines_per_file: 1}\n",
        ),
        ("a.py", "x = 1\ny = 2\n"),
    ]);
    project
        .run(&["baseline", "--config", "strict.yaml"])
        .success();
    project.run(&["baseline"]).success();
    project
        .run(&["check", "--config", "strict.yaml"])
        .success()
        .stdout(contains("1 in the baseline"));
    project
        .run(&["check"])
        .success()
        .stdout(contains("no longer occur").not());
}

#[test]
fn package_findings_survive_renamed_files() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {max_package_width: 2}\n",
        ),
        ("p/m.py", ""),
        ("p/n.py", ""),
        ("p/o.py", ""),
    ]);
    project.run(&["baseline"]).success();
    fs::rename(
        project.0.path().join("p/m.py"),
        project.0.path().join("p/z.py"),
    )
    .unwrap();
    project
        .run(&["check"])
        .success()
        .stdout(contains("no longer occur").not());
}

#[test]
fn strings_do_not_suppress_findings() {
    let marker = "archmonitor:ignore-file max_lines_per_file -- generated";
    let files = [
        ("a.py", format!("HELP = \"# {marker}\"\nx = 1\n")),
        ("b.py", format!("HELP = \"\"\"\n# {marker}\n\"\"\"\n")),
        (
            "c.ts",
            format!("const help = \"// {marker}\";\nlet x = 1;\n"),
        ),
        ("d.ts", format!("const help = `\n// {marker}\n`;\n")),
        (
            "e.rs",
            format!("const HELP: &str = \"// {marker}\";\nfn f() {{}}\n"),
        ),
        (
            "F.java",
            format!("class F {{\n  String h = \"// {marker}\"; }}\n"),
        ),
        (
            "g.go",
            format!("package g\n\nconst help = `\n// {marker}\n`\n"),
        ),
        (
            "h.kt",
            format!("package h\n\nval help = \"\"\"\n// {marker}\n\"\"\"\n"),
        ),
    ];
    let project = Project::new(&[(
        "archmonitor.yaml",
        "severity: error\nrules: {max_lines_per_file: 1}\n",
    )]);
    for (path, contents) in &files {
        project.write(path, contents);
    }
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("8 error(s)"))
        .stdout(contains("suppressed").not());
}

/// Each file holds one finding, with a comment above it.
#[test]
fn comments_cover_the_item_below_them() {
    let marker = "archmonitor:ignore max_function_lines, no_nested_types -- fine";
    let files = [
        ("a.py", format!("import functools\n# {marker}\n@functools.cache\ndef f():\n    x = 1\n    return x\n")),
        ("b.ts", format!("class A {{\n  // {marker}\n  @Dec({{\n    a: 1,\n  }})\n  f() {{\n    return 1;\n  }}\n}}\n")),
        ("c.rs", format!("/// {marker}\n#[inline]\nfn f() {{\n    g();\n}}\n")),
        ("d.cpp", format!("// {marker}\ntemplate <typename T>\nvoid f(T a) {{\n  g();\n}}\n")),
        ("E.java", format!("class E {{\n  /** {marker} */\n  @Override\n  void f() {{\n    g();\n  }}\n}}\n")),
        ("F.cs", format!("class F {{\n  /* About F.\n   * {marker}\n   */\n  [Obsolete]\n  void G() {{\n    H();\n  }}\n}}\n")),
        ("G.java", format!("class G {{\n  /** {marker} */\n  class H {{}}\n}}\n")),
    ];
    let project = Project::new(&[(
        "archmonitor.yaml",
        "severity: error\nrules: {max_function_lines: 1, no_nested_types: true}\n",
    )]);
    for (path, contents) in &files {
        project.write(path, contents);
    }
    project
        .run(&["check"])
        .success()
        .stdout(contains("in 7 file(s), 7 suppressed"));
}

#[test]
fn comments_that_match_nothing_are_noted() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "rules: {max_function_lines: 1, no_nested_types: false}\n",
        ),
        (
            "a.py",
            "# archmonitor:ignore max_function_lines -- too far away\n\ndef f():\n    x = 1\n    return x\n# archmonitor:ignore max_package_width -- off\n",
        ),
    ]);
    project
        .run(&["check"])
        .success()
        .stdout(contains("a.py:1 matches no finding"))
        .stdout(contains("a.py:6").not());
}

#[test]
fn any_file_of_a_package_can_accept_a_finding_about_it() {
    let project = Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {max_package_width: 2}\n",
        ),
        ("p/a.py", ""),
        ("p/b.py", ""),
        (
            "p/n.py",
            "# archmonitor:ignore-file max_package_width -- one adapter per file\n",
        ),
    ]);
    project
        .run(&["check"])
        .success()
        .stdout(contains("1 suppressed"));
}

/// Packages `a` and `b` import each other. `c` and `b` do too.
fn tangled() -> Project {
    Project::new(&[
        (
            "archmonitor.yaml",
            "severity: error\nrules: {no_package_cycles: true}\n",
        ),
        ("a/m.py", "import b.m\n"),
        ("b/m.py", "import a.m\nimport c.m\n"),
        ("c/m.py", "import b.m\n"),
        ("d/m.py", "x = 1\n"),
    ])
}

#[test]
fn a_baseline_does_not_accept_new_cycles() {
    let project = tangled();
    project.run(&["baseline"]).success();
    project
        .run(&["check"])
        .success()
        .stdout(contains("1 in the baseline"));

    // A new package joins the tangle.
    project.write("d/m.py", "import c.m\n");
    project.write("c/m.py", "import b.m\nimport d.m\n");
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("; not in the baseline: c -> d, d -> c"));
    project.write("d/m.py", "x = 1\n");
    project.run(&["check"]).success();

    // A new dependency between packages that are already in it.
    project.write("a/m.py", "import b.m\nimport c.m\n");
    project.run(&["check"]).code(1);
}

#[test]
fn a_cycle_that_shrinks_stays_accepted() {
    let project = tangled();
    project.run(&["baseline"]).success();
    project.write("c/m.py", "x = 1\n");
    project
        .run(&["check"])
        .success()
        .stdout(contains("2 accepted dependencies are on no cycle any more"));
}

#[test]
fn a_comment_on_an_import_accepts_only_cycles_through_it() {
    let project = tangled();
    let comment = "# archmonitor:ignore no_package_cycles -- known";
    project.write("a/m.py", &format!("{comment}\nimport b.m\n"));
    project
        .run(&["check"])
        .code(1)
        .stdout(contains("package cycle: b -> c -> b"))
        .stdout(contains("1 error(s)"))
        .stdout(contains("1 suppressed"));

    project.write("c/m.py", &format!("import b.m  {comment}\n"));
    project
        .run(&["check"])
        .success()
        .stdout(contains("2 suppressed"));
}

#[test]
fn a_comment_on_an_import_without_a_cycle_is_noted() {
    let project = Project::new(&[
        ("archmonitor.yaml", "rules: {no_package_cycles: true}\n"),
        (
            "a/m.py",
            "import b.m  # archmonitor:ignore no_package_cycles -- old\n",
        ),
        ("b/m.py", ""),
    ]);
    project
        .run(&["check"])
        .success()
        .stdout(contains("a/m.py:1 matches no finding"));
}

#[test]
fn components_accept_comments_in_markup_and_scripts() {
    let marker = "archmonitor:ignore";
    let project = Project::new(&[(
        "archmonitor.yaml",
        "severity: error\nrules: {max_lines_per_file: 3, max_function_lines: 1}\n",
    )]);
    project.write(
        "a.vue",
        &format!("<!-- {marker}-file max_lines_per_file -- one page -->\n<template/>\n<script>\n// {marker} max_function_lines -- short\nfunction f() {{\n  return 1;\n}}\n</script>\n"),
    );
    project
        .run(&["check"])
        .success()
        .stdout(contains("2 suppressed"));
}
