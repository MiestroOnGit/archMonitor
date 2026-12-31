//! Graph queries can use indexes even when the config has no active rules.

use super::{index, shop, Project, WITH_INDEX};
use assert_cmd::cargo::cargo_bin_cmd;
use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::{contains, starts_with};

const QUERIES: &[(&[&str], &str)] = &[
    (&["graph"], "{"),
    (&["graph", "--format", "dot"], "digraph"),
    (&["allows", "shop.js", "--external", "tax"], "yes:"),
];

fn command(project: &Project, args: &[&str]) -> Command {
    let mut cmd = cargo_bin_cmd!("archmonitor");
    cmd.current_dir(project.0.path().join("src"))
        .env("XDG_CACHE_HOME", project.1.path())
        .args(args);
    cmd
}

#[test]
fn queries_resolve_command_line_paths_from_here_and_configured_paths_from_the_root() {
    let project = Project::new(&format!("roots: [src]\n{WITH_INDEX}"));
    project.write("build/index.scip", b"broken");
    project.write("src/local.scip", &index("file:///code", &[shop()]));
    for (args, start) in QUERIES {
        command(&project, args)
            .args(["--scip", "local.scip"])
            .assert()
            .success()
            .stdout(starts_with(*start).and(contains("note ").not()))
            .stderr(contains("ignoring optional SCIP index").and(contains("index.scip")));
        command(&project, args)
            .args(["--scip", "missing.scip", "--scip", "local.scip"])
            .assert()
            .code(2)
            .stderr(contains("missing.scip"));
    }
}

#[test]
fn required_coverage_applies_to_queries_but_not_to_listing_commands() {
    let project = Project::new("roots: [src]\nscip: {mode: required}\n");
    let run = |args: &[&str]| command(&project, args).assert();
    for (args, _) in QUERIES {
        run(args).code(2).stderr(contains("cover no source files"));
    }
    for args in [&["rules", "--active"][..], &["schema"], &["languages"]] {
        run(args).success();
    }
    project.write("index.scip", &index("file:///code", &[shop()]));
    for (args, start) in QUERIES {
        run(args).success().stdout(starts_with(*start));
    }
}
