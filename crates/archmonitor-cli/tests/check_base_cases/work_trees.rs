//! Work trees that Git variables name by a path from the current directory.

use super::*;

/// A repository whose Git directory is apart from it, as `GIT_DIR` then names it.
fn apart(files: &[(&str, &str)]) -> (Repository, TempDir) {
    let repository = Repository::new(files);
    let place = TempDir::new().unwrap();
    let store = place.path().join("store.git");
    fs::rename(repository.path().join(".git"), store).unwrap();
    (repository, place)
}

#[test]
fn a_work_tree_can_be_named_from_a_project_below_it() {
    let files = [
        ("services/api/archmonitor.yaml", &*config("")),
        ("services/api/src/a.py", &function("load", 40)),
    ];
    let (repository, place) = apart(&files);
    let store = place.path().join("store.git");
    let variables = [("GIT_DIR", &*store), ("GIT_WORK_TREE", Path::new("../.."))];
    let check = repository.check_in("services/api", &[], &variables);
    check.success().stdout(contains(KNOWN));
}

#[test]
fn a_work_tree_can_be_named_from_a_directory_of_the_project() {
    let files = [(CONFIG, &*config("")), ("src/a.py", &function("load", 40))];
    let (repository, place) = apart(&files);
    let store = place.path().join("store.git");
    let variables = [("GIT_DIR", &*store), ("GIT_WORK_TREE", Path::new(".."))];
    let check = repository.check_in("src", &[], &variables);
    check.success().stdout(contains(KNOWN));
}
