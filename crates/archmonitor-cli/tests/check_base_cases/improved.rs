//! A finding of the baseline that has become better since.

use super::*;

impl Repository {
    fn commit_to_main(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "more"]);
        self.git(&["branch", "-f", "main"]);
    }
}

/// `main` has a function that the baseline accepts at 100 lines. Then a change makes it
/// 60 lines long, and nobody writes the baseline again.
fn improved(settings: &str) -> Repository {
    let files = [
        (CONFIG, &*config(settings)),
        ("src/a.py", &function("load", 100)),
    ];
    let repository = Repository::new(&files);
    let mut command = cargo_bin_cmd!("archmonitor");
    let baseline = command.current_dir(repository.path()).arg("baseline");
    baseline.assert().success();
    repository.commit_to_main();
    repository.write("src/a.py", &function("load", 60));
    repository.commit_to_main();
    repository
}

#[test]
fn an_improved_value_is_the_new_limit() {
    let repository = improved("");
    repository.check().success();
    repository.write("src/a.py", &function("load", 61));
    let message = "function load has 61 line(s); maximum is 10, and it was 60 before this change";
    repository.check().code(1).stdout(contains(message));
    repository.write("src/a.py", &function("load", 59));
    repository.check().success();
}

#[test]
fn unlimited_growth_has_no_new_limit() {
    let repository = improved("baseline:\n  growth: any\n");
    repository.write("src/a.py", &function("load", 90));
    repository.check().success();
}
