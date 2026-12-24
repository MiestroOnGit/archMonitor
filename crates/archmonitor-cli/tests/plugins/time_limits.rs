//! A plugin that does not answer in time is stopped.

use crate::harness::{answer, answering, is_running, Plugins, HANGING, TIMEOUT};
use std::fs;
use std::time::Duration;

/// Far longer than any time limit here. A run that takes this long hangs.
const HANGS: Duration = Duration::from_secs(120);

#[test]
fn a_plugin_that_does_not_answer_the_start_up_request_is_stopped_and_listed_as_broken() {
    let mut plugins = Plugins::new();
    let plugin = plugins.add("bin", "demo", HANGING);
    let path = plugin.display();
    let broken = format!(
        "demo\t\tbroken plugin {path}: plugin {path} did not answer the start-up request \
         within 1 s and was stopped ({TIMEOUT} sets the limit in seconds)\n"
    );

    plugins
        .command()
        .env(TIMEOUT, "1")
        .arg("languages")
        .timeout(HANGS)
        .assert()
        .success()
        .stdout(predicates::str::contains(broken));
    assert!(!is_running(&plugin), "the plugin is still running");
}

#[test]
fn check_skips_a_plugin_that_does_not_answer_the_start_up_request() {
    let mut plugins = Plugins::new();
    let plugin = plugins.add("bin", "demo", HANGING);
    let warning = format!(
        "archmonitor: skipping external plugin: plugin {} did not answer the start-up request \
         within 1 s and was stopped ({TIMEOUT} sets the limit in seconds)\n",
        plugin.display()
    );

    plugins
        .command()
        .env(TIMEOUT, "1")
        .arg("check")
        .timeout(HANGS)
        .assert()
        .success()
        .stderr(predicates::str::contains(warning));
    assert!(!is_running(&plugin), "the plugin is still running");
}

#[test]
fn a_plugin_that_does_not_finish_extraction_is_stopped_and_fails_the_check() {
    let mut plugins = Plugins::new();
    // Answer the start-up request, which has no files, and hang on any other.
    let body = format!(
        "request=$(cat)\ncase \"$request\" in\n*'\"files\":[]}}') printf '%s\\n' '{}' ;;\n*) {HANGING} ;;\nesac",
        answer("demo")
    );
    let plugin = plugins.add("bin", "demo", &body);
    fs::write(plugins.project().join("a.demo"), "text\n").unwrap();
    // The same kind of error as that of a plugin that exits with a failure.
    let error = format!(
        "archmonitor: frontend demo: plugin {} did not answer the request with files \
         within 10 s and was stopped ({TIMEOUT} sets the limit in seconds)",
        plugin.display()
    );

    // The start-up request has the same limit, so leave it the default time.
    plugins
        .command()
        .env(TIMEOUT, "10")
        .arg("check")
        .timeout(HANGS)
        .assert()
        .code(2)
        .stdout("")
        .stderr(predicates::str::contains(error));
    assert!(!is_running(&plugin), "the plugin is still running");
}

#[test]
fn zero_is_no_time_limit() {
    let mut plugins = Plugins::new();
    let plugin = plugins.add("bin", "demo", &format!("sleep 2\n{}", answering("demo")));

    plugins
        .command()
        .env(TIMEOUT, "0")
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains(format!(
            "demo\tdemo\tplugin {}\n",
            plugin.display()
        )));
}

#[test]
fn a_time_limit_that_is_not_a_number_of_seconds_is_an_error() {
    let plugins = Plugins::new();
    for command in ["languages", "check", "graph", "baseline"] {
        plugins
            .command()
            .env(TIMEOUT, "10s")
            .arg(command)
            .assert()
            .code(2)
            .stdout("")
            .stderr(format!(
                "archmonitor: {TIMEOUT} must be a whole number of seconds, or 0 for no limit, \
                 but it is '10s'\n"
            ));
    }
}
