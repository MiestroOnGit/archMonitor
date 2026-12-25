//! What the copy of the old version holds for `check --base`, and what stays outside it.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const CONFIG: &str = "archmonitor.yaml";
const KNOWN: &str = "1 from before this change";

struct Repository(TempDir);

impl Repository {
    /// The branch `main` holds `files`, and `change` starts there.
    fn new(files: &[(&str, &str)]) -> Self {
        let repository = Self(TempDir::new().unwrap());
        repository.git(&["init", "-q", "-b", "main"]);
        for (path, contents) in files {
            repository.write(path, contents);
        }
        repository.git(&["add", "-A"]);
        repository.git(&["commit", "-q", "-m", "state"]);
        repository.git(&["checkout", "-q", "-b", "change"]);
        repository
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.path()).args(identity).args(args);
        let output = without_hook(&mut command).output().unwrap();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {args:?}: {message}");
    }

    fn check_in(&self, directory: &str, args: &[&str], variables: &[(&str, &Path)]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.path().join(directory));
        command.envs(variables.iter().copied());
        command.args(["check", "--base", "main"]);
        command.args(args).assert()
    }

    fn check(&self) -> Assert {
        self.check_in(".", &[], &[])
    }
}

/// Git tells the commands of a hook which repository to use. A test that runs in one
/// must not touch that repository.
fn without_hook(command: &mut Command) -> &mut Command {
    let names = [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_COMMON_DIR",
    ];
    names
        .iter()
        .fold(command, |command, name| command.env_remove(name))
}

fn config(settings: &str) -> String {
    format!(
        "version: 1\nseverity: error\nroots: [src]\n{settings}rules:\n  max_function_lines: 10\n"
    )
}

fn function(name: &str, lines: usize) -> String {
    format!("def {name}():\n{}", "    x = 1\n".repeat(lines - 1))
}

const CYCLES: &str =
    "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_package_cycles: true\n";

impl Repository {
    /// The state as it is now becomes that of `main`.
    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "more"]);
        self.git(&["branch", "-f", "main"]);
    }

    /// An old cycle that shows only with the include path of the build.
    fn with_c_cycle() -> Self {
        Self::new(&[
            (CONFIG, CYCLES),
            (".gitignore", "build/\ntmp/\nt mp/\n"),
            ("src/a/a.c", "#include \"util.h\"\n"),
            ("src/a/a.h", ""),
            ("src/b/b.c", "#include \"../a/a.h\"\n"),
            ("src/b/util.h", ""),
            ("src/c/util.h", ""),
        ])
    }

    /// As a build writes it: with full paths, and on Windows without their canonical form.
    fn root(&self) -> std::path::PathBuf {
        match self.path() {
            path if cfg!(windows) => path.to_path_buf(),
            path => path.canonicalize().unwrap(),
        }
    }

    fn compile_with(&self, command: serde_json::Value) -> String {
        let file = self.root().join("src/a/a.c");
        let mut entry = serde_json::json!([{"directory": self.root(), "file": file}]);
        let name = if command.is_array() {
            "arguments"
        } else {
            "command"
        };
        entry[0][name] = command;
        let text = entry.to_string();
        self.write("build/compile_commands.json", &text);
        text
    }
}

#[cfg(unix)]
#[test]
fn nothing_outside_the_copy_changes() {
    let repository = Repository::with_c_cycle();
    let build = repository.root().join("build");
    let link = repository.path().join("compile_commands.json");
    std::os::unix::fs::symlink(build.join("compile_commands.json"), link).unwrap();
    std::os::unix::fs::symlink(&build, repository.path().join("out")).unwrap();
    repository.commit();
    let include = format!("-I{}/src/b", repository.root().display());
    let text = repository.compile_with(serde_json::json!(["cc", include]));
    let check = repository.check().success();
    check.stdout(contains(KNOWN).and(contains("did not resolve").not()));
    let after = fs::read_to_string(build.join("compile_commands.json")).unwrap();
    assert_eq!(after, text);
}

#[test]
fn a_command_names_the_repository_in_many_ways() {
    let repository = Repository::with_c_cycle();
    repository.write("src/a/a.c", "#include \"src/b/util.h\"\n");
    repository.commit();
    let root = repository.root().display().to_string().replace('\\', "/");
    let temporary = repository.path().join("t mp");
    fs::create_dir(&temporary).unwrap();
    let variables = ["TMPDIR", "TMP", "TEMP"].map(|name| (name, temporary.as_path()));
    for command in [
        format!("cc -I{root} -c {root}/src/a/a.c"),
        format!("cc \"-I{root}\" -c {root}/src/a/a.c"),
    ] {
        repository.compile_with(command.into());
        repository.check().success().stdout(contains(KNOWN));
        let check = repository.check_in(".", &[], &variables).success();
        check.stdout(contains(KNOWN));
    }
}

#[test]
fn a_config_deep_in_an_ignored_directory_counts_for_both_versions() {
    let extends = r#"{"extends": "./.gen/ts/tsconfig"} // made by a build"#;
    let repository = Repository::new(&[
        (CONFIG, CYCLES),
        (".gitignore", ".gen/\n"),
        ("tsconfig.json", extends),
        ("src/lib/x.ts", "import { y } from '../routes/y';\n"),
        ("src/routes/y.ts", "import { x } from '$lib/x';\n"),
    ]);
    repository.write(".gen/ts/tsconfig.json", r#"{"extends": "../base.json"}"#);
    let paths = r#"{"compilerOptions": {"paths": {"$lib/*": ["../src/lib/*"]}}}"#;
    repository.write(".gen/base.json", paths);
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn an_ignored_baseline_has_no_old_version() {
    let files = [
        (CONFIG, &*config("")),
        (".gitignore", "*.baseline.json\n"),
        ("src/a.py", &function("load", 100)),
    ];
    let repository = Repository::new(&files);
    repository.write("src/a.py", &function("load", 500));
    let mut command = cargo_bin_cmd!("archmonitor");
    let baseline = command.current_dir(repository.path()).arg("baseline");
    baseline.assert().success();
    let message = "it was 100 before this change; the changed baseline accepts it";
    repository.check().code(1).stdout(contains(message));
}

#[test]
fn a_change_may_leave_ignored_files_to_git() {
    let files = [
        (CONFIG, &*config("respect_gitignore: false\n")),
        (".gitignore", "gen.py\n"),
        ("src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("src/gen.py", &function("made", 40));
    repository.write(CONFIG, &config(""));
    repository.check().success();
}

#[cfg(unix)]
#[test]
fn a_root_can_be_a_link_to_an_ignored_directory() {
    let rules = config("").replace("[src]", "[src, generated]");
    let files = [
        (CONFIG, &*rules),
        (".gitignore", "build/\n"),
        ("src/a.py", ""),
        ("build/generated/b.py", &function("made", 40)),
    ];
    let repository = Repository::new(&files);
    let link = repository.path().join("generated");
    std::os::unix::fs::symlink("build/generated", link).unwrap();
    repository.commit();
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_filter_for_source_files_runs_on_the_old_ones_too() {
    let repository = Repository::new(&[(CONFIG, &config("")), ("src/a.py", "")]);
    repository.git(&["config", "filter.crypt.clean", "tr a-z n-za-m"]);
    repository.git(&["config", "filter.crypt.smudge", "tr a-z n-za-m"]);
    repository.git(&["config", "filter.crypt.required", "true"]);
    repository.write(".gitattributes", "src/secret/** filter=crypt\n");
    repository.write("src/secret/a.py", &function("load", 40));
    repository.commit();
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_work_tree_can_lie_apart_from_its_repository() {
    let files = [(CONFIG, &*config("")), ("src/a.py", &function("load", 40))];
    let repository = Repository::new(&files);
    let place = TempDir::new().unwrap();
    let store = place.path().join("store.git");
    fs::rename(repository.path().join(".git"), &store).unwrap();
    let variables = [("GIT_DIR", &*store), ("GIT_WORK_TREE", repository.path())];
    let check = repository.check_in(".", &[], &variables).success();
    check.stdout(contains(KNOWN));
}

#[test]
fn a_config_above_that_does_not_cover_the_project_does_not_count() {
    for settings in ["roots: [libs]", "roots: [.]\nexclude: ['services/**']"] {
        let above = config("").replace("roots: [src]", settings);
        let repository = Repository::new(&[(CONFIG, &above), ("libs/a.py", "")]);
        repository.write("services/new/archmonitor.yaml", &config(""));
        repository.write("services/new/src/a.py", &function("load", 40));
        let check = repository.check_in("services/new", &[], &[]).code(1);
        check.stdout(contains("function load has 40 line(s)"));
    }
}

#[test]
fn a_root_that_only_a_build_makes_may_be_missing_in_the_base() {
    let rules = config("").replace("[src]", "[src, generated]");
    let files = [
        (CONFIG, &*rules),
        (".gitignore", "generated/\n"),
        ("src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("generated/b.py", "x = 1\n");
    repository.check().success();
}

#[test]
fn ignored_source_files_are_no_part_of_the_change() {
    let rules = config("respect_gitignore: false\n");
    let files = [
        (CONFIG, &*rules),
        (".gitignore", "gen.py\nout/\n"),
        ("src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("src/gen.py", &function("made", 40));
    repository.write("src/out/deep/b.py", &function("built", 40));
    let known = contains("2 from before this change");
    repository.check().success().stdout(known);
}

#[test]
fn filters_run_only_on_files_that_the_check_reads() {
    let repository = Repository::new(&[(CONFIG, &config("")), ("src/a.py", "")]);
    repository.write(
        ".gitattributes",
        "data/** filter=big\ntools/** filter=big\n",
    );
    for path in ["data/a.json", "data/b.yaml", "tools/gen.py"] {
        repository.write(path, "x\n");
    }
    repository.commit();
    repository.git(&["config", "filter.big.smudge", "false"]);
    repository.git(&["config", "filter.big.required", "true"]);
    repository.check().success();
}

#[test]
fn a_file_with_a_filter_may_get_another_name() {
    let repository = Repository::new(&[(CONFIG, &config("")), ("src/a.py", "")]);
    repository.git(&["config", "filter.crypt.clean", "tr a-z n-za-m"]);
    repository.git(&["config", "filter.crypt.smudge", "tr a-z n-za-m"]);
    repository.write(".gitattributes", "src/secret/** filter=crypt\n");
    let long = function("load", 40);
    repository.write("src/secret/a.py", &long);
    repository.commit();
    repository.git(&["mv", "src/secret/a.py", "src/secret/b.py"]);
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_change_may_add_a_filter() {
    let files = [(CONFIG, &*config("")), ("src/a.py", &function("load", 40))];
    let repository = Repository::new(&files);
    repository.git(&["config", "filter.crypt.clean", "tr a-z n-za-m"]);
    repository.git(&["config", "filter.crypt.smudge", "tr a-z n-za-m"]);
    repository.write(".gitattributes", "src/** filter=crypt\n");
    repository.check().success().stdout(contains(KNOWN));
}

#[cfg(unix)]
#[test]
fn an_ignored_link_can_lead_to_an_ignored_root() {
    let rules = config("").replace("[src]", "[src, generated]");
    let files = [
        (CONFIG, &*rules),
        (".gitignore", "build/\n/generated\n"),
        ("src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("build/generated/b.py", &function("made", 40));
    let link = repository.path().join("generated");
    std::os::unix::fs::symlink("build/generated", link).unwrap();
    repository.check().success().stdout(contains(KNOWN));
}

#[cfg(unix)]
#[test]
fn a_link_can_lead_to_a_build_directory_that_git_ignores() {
    let repository = Repository::with_c_cycle();
    repository.write(".gitignore", "out/\n");
    std::os::unix::fs::symlink("out", repository.path().join("build")).unwrap();
    repository.commit();
    fs::create_dir(repository.path().join("out")).unwrap();
    let command = format!("cc -I{}/src/b -c src/a/a.c", repository.root().display());
    repository.compile_with(command.into());
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn a_config_that_the_change_adds_and_excludes_is_not_read() {
    let files = [
        (CONFIG, &*config("")),
        (".gitignore", "out/\n"),
        ("src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("out/x", "");
    repository.write("src/fixtures/bad/archmonitor.yaml", "rulez: [");
    repository.write(CONFIG, &config("exclude: [src/fixtures]\n"));
    repository.check().success();
}

#[test]
fn an_ignored_file_above_the_project_is_ignored_in_a_separate_work_tree() {
    let files = [
        (".gitignore", "made.py\n"),
        ("api/archmonitor.yaml", &*config("")),
        ("api/src/a.py", ""),
    ];
    let repository = Repository::new(&files);
    repository.write("api/src/made.py", &function("made", 40));
    let place = TempDir::new().unwrap();
    let store = place.path().join("store.git");
    fs::rename(repository.path().join(".git"), &store).unwrap();
    let variables = [("GIT_DIR", &*store), ("GIT_WORK_TREE", repository.path())];
    repository.check_in("api", &[], &variables).success();
}
