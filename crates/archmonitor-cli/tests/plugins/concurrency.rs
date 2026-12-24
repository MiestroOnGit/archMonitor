//! All plugins get the start-up request at the same time.

use crate::harness::{answering, Plugins};
use std::path::Path;

/// Shell lines that wait until `file` exists, for up to 30 seconds.
fn wait_for(file: &Path) -> String {
    let file = file.display();
    format!("n=0\nuntil [ -e '{file}' ] || [ $n -ge 300 ]; do sleep 0.1; n=$((n + 1)); done")
}

/// A plugin that takes two seconds to answer. It waits for `other` to start,
/// and notes whether `other` was still running when it was done itself.
fn slow_beside(root: &Path, name: &str, other: &str) -> String {
    let wait = wait_for(&root.join(format!("{other}.started")));
    let (own, other) = (root.join(name), root.join(other));
    let (own, other) = (own.display(), other.display());
    let answer = answering(name);
    format!(
        ": >'{own}.started'\n{wait}\nsleep 2\n\
         if [ -e '{other}.started' ] && [ ! -e '{other}.ended' ]; then : >'{own}.overlapped'; fi\n\
         : >'{own}.ended'\n{answer}"
    )
}

#[test]
fn slow_plugins_answer_the_start_up_request_at_the_same_time() {
    let mut plugins = Plugins::new();
    let root = plugins.root().to_path_buf();
    let one = plugins.add("first", "one", &slow_beside(&root, "one", "two"));
    let two = plugins.add("second", "two", &slow_beside(&root, "two", "one"));

    let listed = |name: &str, plugin: &Path| {
        predicates::str::contains(format!("{name}\t{name}\tplugin {}\n", plugin.display()))
    };
    let ran = plugins.command().arg("languages").assert().success();
    ran.stdout(listed("one", &one)).stdout(listed("two", &two));

    // One after the other, neither would find the other one running.
    let overlapped = |name: &str| root.join(format!("{name}.overlapped")).exists();
    assert!(
        overlapped("one") || overlapped("two"),
        "the plugins ran one after the other"
    );
}

#[test]
fn broken_plugins_are_listed_in_the_order_of_path_and_not_as_they_finish() {
    let mut plugins = Plugins::new();
    let quick_done = plugins.root().join("quick.ended");
    let wait = wait_for(&quick_done);
    let late = plugins.add("first", "late", &format!("{wait}\nexit 3"));
    let quick = format!(": >'{}'\nexit 3", quick_done.display());
    let quick = plugins.add("second", "quick", &quick);

    let ran = plugins.command().arg("languages").assert().success();
    let stdout = String::from_utf8_lossy(&ran.get_output().stdout).into_owned();
    let line_of = |plugin: &Path| {
        let broken = format!("broken plugin {}", plugin.display());
        let line = stdout.lines().position(|line| line.contains(&broken));
        line.unwrap_or_else(|| panic!("{} is not listed in:\n{stdout}", plugin.display()))
    };
    assert!(line_of(&late) < line_of(&quick), "{stdout}");
}
