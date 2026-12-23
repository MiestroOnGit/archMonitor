//! Which files on `PATH` count as plugins.

use crate::harness::{answering, Plugins};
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
