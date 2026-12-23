//! Which files on `PATH` count as plugins.

use crate::harness::{answering, Plugins};
use predicates::prelude::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn a_file_that_cannot_run_does_not_hide_a_plugin_later_on_path() {
    let mut plugins = Plugins::new();
    let unusable = plugins.add("first", "demo", &answering("demo"));
    fs::set_permissions(&unusable, fs::Permissions::from_mode(0o644)).unwrap();
    let usable = plugins.add("second", "demo", &answering("demo"));

    let listed = format!("demo\tdemo\tplugin {}\n", usable.display());
    plugins
        .command()
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains(listed));
}

#[test]
fn a_plugin_for_a_built_in_language_is_never_started() {
    let mut plugins = Plugins::new();
    let marker = plugins.root().join("started");
    let body = format!(": >'{}'\n{}", marker.display(), answering("stub"));
    plugins.add("bin", "stub", &body);
    fs::write(plugins.project().join("a.stub"), "stub package a\n").unwrap();

    for command in ["languages", "check", "graph", "baseline"] {
        let ran = plugins.command().arg(command).assert().success();
        if command == "languages" {
            ran.stdout(predicates::str::contains("stub\tstub\tbuilt-in\n"))
                .stdout(predicates::str::contains("plugin").not());
        }
        assert!(!marker.exists(), "`{command}` started the plugin");
    }
}

#[test]
fn plugins_in_one_directory_are_started_in_the_order_of_their_names() {
    let mut plugins = Plugins::new();
    for name in ["zzz", "mmm", "aaa", "bbb"] {
        plugins.add("bin", name, &answering("shared"));
    }
    let first = plugins.root().join("bin/archmonitor-plugin-aaa");

    // The first one gets the language id that all of them report.
    let listed = format!("shared\tshared\tplugin {}\n", first.display());
    plugins
        .command()
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains(listed))
        .stdout(predicates::str::contains("'shared', which is taken").count(3));
}
