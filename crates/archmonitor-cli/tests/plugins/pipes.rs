//! Plugins that read and write in an unusual order.

use crate::harness::{answer, answering, Plugins};
use std::fs;

/// A project with a file for the `demo` plugin that does not fit into a pipe.
fn with_large_file(body: &str) -> Plugins {
    let mut plugins = Plugins::new();
    plugins.add("bin", "demo", body);
    fs::write(plugins.project().join("big.demo"), "x".repeat(400_000)).unwrap();
    plugins
}

fn check_reads_one_file(plugins: &Plugins) {
    plugins
        .command()
        .arg("check")
        .assert()
        .success()
        .stderr("")
        .stdout(predicates::str::contains("in 1 file(s)"));
}

#[test]
fn a_plugin_may_answer_without_reading_its_input() {
    let body = format!("printf '%s\\n' '{}'", answer("demo"));
    check_reads_one_file(&with_large_file(&body));
}

#[test]
fn a_plugin_may_fill_its_output_before_it_reads_its_input() {
    // JSON may start with any amount of white space.
    let body = format!(
        "head -c 200000 /dev/zero | tr '\\0' ' '\n{}",
        answering("demo")
    );
    check_reads_one_file(&with_large_file(&body));
}

#[test]
fn a_plugin_may_read_a_large_request_slowly() {
    let body = format!("sleep 1\n{}", answering("demo"));
    check_reads_one_file(&with_large_file(&body));
}
