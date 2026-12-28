//! Source roots, projects, and repositories that are named in other ways.

use super::*;

#[test]
fn a_root_with_a_full_path_belongs_to_both_versions() {
    let repository = Repository::new(&[("src/a.py", "")]);
    let root = repository.path().join("src").display().to_string();
    let root = format!("['{}']", root.replace('\\', "/"));
    let rules = config("").replace("[src]", &root);
    repository.write(CONFIG, &rules);
    repository.write("src/a.py", &function("load", 40));
    repository.git(&["add", "-A"]);
    repository.git(&["commit", "-q", "-m", "state"]);
    repository.git(&["branch", "-f", "main"]);
    repository.check().success().stdout(contains(KNOWN));

    repository.write("src/b.py", &function("new", 40));
    let message = "function new has 40 line(s); maximum is 10";
    repository.check().code(1).stdout(contains(message));
    // The path of the root is in the rules too, and its random name can contain a 10.
    repository.write(CONFIG, &rules.replace("lines: 10", "lines: 100"));
    let message = "the changed config accepts it";
    repository.check().code(1).stdout(contains(message));
}

#[test]
fn relative_places_of_a_repository_count_from_any_directory() {
    let long = function("load", 40);
    let files = [
        ("README.md", "x"),
        ("services/api/archmonitor.yaml", &*config("")),
        ("services/api/src/a.py", &*long),
    ];
    let repository = Repository::new(&files);
    // Beside the project, so that a relative path leads to it.
    fs::rename(
        repository.path().join(".git"),
        repository.path().join("store.git"),
    )
    .unwrap();
    repository.write("services/api/src/a.py", &format!("# A comment\n{long}"));
    for (directory, top) in [("services/api", "../.."), ("services/api/src", "../../..")] {
        let store = format!("{top}/store.git");
        let variables = [
            ("GIT_DIR", Path::new(&store)),
            ("GIT_WORK_TREE", Path::new(top)),
        ];
        let check = repository.check_in(directory, &[], &variables).success();
        check.stdout(contains(KNOWN));
    }
}

#[test]
fn no_filter_runs_beside_a_root_that_moves() {
    let files = [
        (CONFIG, &*config("")),
        (".gitattributes", "tools/** filter=big\n"),
        ("src/a.py", &function("load", 40)),
        ("tools/gen.py", "x = 1\n"),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "src", "lib"]);
    repository.git(&["config", "filter.big.smudge", "false"]);
    repository.git(&["config", "filter.big.required", "true"]);
    repository.write(CONFIG, &config("").replace("src", "lib"));
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_part_that_the_config_above_drops_gets_the_rules_of_its_project() {
    let above = |roots: &str| config("").replace("[src]", roots).replace("10", "50");
    for covered in ["[other, api/part]", "[other, api]"] {
        let files = [
            (CONFIG, &*above(covered)),
            ("other/a.py", ""),
            ("api/part/a.py", &function("load", 40)),
        ];
        let repository = Repository::new(&files);
        repository.write(CONFIG, &above("[other]"));
        let own = config("").replace("[src]", "[part]");
        repository.write("api/archmonitor.yaml", &own);
        repository.check_in("api", &[], &[]).success();
        repository.write("api/part/b.py", &function("new", 40));
        let check = repository.check_in("api", &[], &[]).code(1);
        check.stdout(contains("function new").and(contains("function load").not()));
    }
}

#[test]
fn both_configs_report_a_new_finding_once() {
    let above = |roots: &str| config("").replace("[src]", roots);
    let files = [
        (CONFIG, &*above("[other, api/part]")),
        ("other/a.py", ""),
        ("api/part/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write(CONFIG, &above("[other]"));
    let own = config("").replace("[src]", "[part]");
    repository.write("api/archmonitor.yaml", &own);
    repository.write("api/part/b.py", &function("new", 40));
    let check = repository.check_in("api", &[], &[]).code(1);
    check.stdout(
        contains("function new")
            .count(1)
            .and(contains("1 error(s)")),
    );
}

#[cfg(unix)]
#[test]
fn an_ignored_link_to_known_code_shows_what_the_change_adds() {
    let rules = config("").replace("[src]", "[generated]");
    let files = [
        (CONFIG, &*rules),
        (".gitignore", "/generated\n"),
        ("packages/made/a.py", &function("load", 40)),
    ];
    let repository = Repository::new(&files);
    let link = repository.path().join("generated");
    std::os::unix::fs::symlink("packages/made", link).unwrap();
    repository.check().success().stdout(contains(KNOWN));
    repository.write("packages/made/b.py", &function("new", 40));
    repository.git(&["add", "-A"]);
    repository.git(&["commit", "-q", "-m", "state"]);
    let check = repository.check().code(1);
    check.stdout(contains("function new").and(contains(KNOWN)));
    // Behind the link, the file has another name now.
    fs::remove_file(repository.path().join("packages/made/b.py")).unwrap();
    repository.git(&["mv", "packages/made/a.py", "packages/made/c.py"]);
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_project_can_get_another_directory() {
    let files = [
        ("services/api/archmonitor.yaml", &*config("")),
        ("services/api/src/a.py", &function("load", 40)),
        ("services/api/src/b.py", "x = 'some text'\n"),
        ("README.md", "text\n"),
    ];
    let repository = Repository::new(&files);
    repository.git(&["mv", "services/api", "services/web"]);
    repository.git(&["mv", "services/web/src/a.py", "services/web/src/c.py"]);
    let check = || repository.check_in("services/web", &[], &[]);
    check().success().stdout(contains(KNOWN));
    // The rules from before the change are those of the old directory.
    let loose = config("").replace(": 10\n", ": 100\n");
    repository.write("services/web/archmonitor.yaml", &loose);
    repository.write("services/web/src/new.py", &function("fresh", 40));
    let message = "src/new.py:1 function fresh has 40 line(s); maximum is 10; the changed config";
    check().code(1).stdout(contains(message));
}
