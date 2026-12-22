//! A project with two modules, and what a check of it reports.

use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

pub struct Project(TempDir);

impl Project {
    /// Two modules in which `db` imports `api`, and `api/web.py` holds two types.
    /// `billing` also imports the `api` of `legacy`.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let project = Self(TempDir::new().unwrap());
        for module in ["billing", "legacy"] {
            let file = |path: &str| format!("modules/{module}/{path}");
            project.write(&file("api/__init__.py"), "");
            project.write(&file("api/web.py"), "class A: pass\nclass B: pass\n");
            project.write(&file("db/__init__.py"), "");
            project.write(&file("db/repo.py"), "from ..api import web\n");
        }
        let foreign = "from modules.legacy.api import web\n";
        project.write("modules/billing/db/foreign.py", foreign);
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    }

    pub fn write(&self, path: &str, contents: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    pub fn check(&self, directory: &str, args: &[&str]) -> Report {
        let output = cargo_bin_cmd!("archmonitor")
            .current_dir(self.0.path().join(directory))
            .args(["check", "--format", "json"])
            .args(args)
            .output()
            .unwrap();
        let report = serde_json::from_slice(&output.stdout);
        Report(report.unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr))))
    }

    /// The message of a config error, with `/` in its paths on Windows too.
    pub fn error(&self) -> String {
        let output = cargo_bin_cmd!("archmonitor")
            .current_dir(self.0.path())
            .arg("check")
            .assert()
            .code(2)
            .get_output()
            .clone();
        let message = String::from_utf8(output.stderr).unwrap();
        message.replace('\\', "/")
    }
}

pub struct Report(Value);

impl Report {
    /// Severity, rule, and file of each finding, sorted.
    pub fn findings(&self) -> Vec<String> {
        let findings = self.0["findings"].as_array().unwrap().iter();
        let text = |finding: &Value, key: &str| finding[key].as_str().unwrap().to_string();
        let mut found: Vec<String> = findings
            .map(|item| {
                let (severity, rule) = (text(item, "severity"), text(item, "rule_id"));
                format!("{severity} {rule} {}", text(item, "file"))
            })
            .collect();
        found.sort();
        found
    }

    pub fn notes(&self) -> Vec<&str> {
        let notes = self.0["notes"].as_array().unwrap().iter();
        notes.map(|note| note.as_str().unwrap()).collect()
    }

    pub fn files_checked(&self) -> u64 {
        self.0["files_checked"].as_u64().unwrap()
    }
}

/// The root config of most tests.
pub const ROOT: (&str, &str) = (
    "archmonitor.yaml",
    "severity: error\nrules: {max_types_per_file: 5}\n",
);
