//! Fake plugins: shell scripts in directories on `PATH`.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A valid answer of the plugin for `language`, which reads files of that name.
fn answer(language: &str) -> String {
    format!(
        r#"{{"protocol_version":1,"file_extensions":["{language}"],"facts":{{"language":"{language}","packages":[],"types":[],"edges":[],"implementations":[],"injections":[],"unresolved":[],"diagnostics":[]}}}}"#
    )
}

/// A shell body that reads the request and prints a valid answer.
pub fn answering(language: &str) -> String {
    format!("cat >/dev/null\nprintf '%s\\n' '{}'", answer(language))
}

/// Directories of fake plugins, and a project to run the CLI in.
pub struct Plugins {
    root: TempDir,
    path: Vec<PathBuf>,
}

impl Plugins {
    pub fn new() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir(root.path().join("project")).unwrap();
        fs::write(root.path().join("project/archmonitor.yaml"), "version: 1\n").unwrap();
        Self {
            root,
            path: Vec::new(),
        }
    }

    /// The directory above the project and the plugin directories.
    pub fn root(&self) -> &Path {
        self.root.path()
    }

    pub fn project(&self) -> PathBuf {
        self.root.path().join("project")
    }

    /// Write `archmonitor-plugin-<language>` with this shell body into `dir`.
    /// The directories go on `PATH` in the order of their first plugin.
    pub fn add(&mut self, dir: &str, language: &str, body: &str) -> PathBuf {
        let dir = self.root.path().join(dir);
        if !self.path.contains(&dir) {
            fs::create_dir_all(&dir).unwrap();
            self.path.push(dir.clone());
        }
        let plugin = dir.join(format!("archmonitor-plugin-{language}"));
        fs::write(&plugin, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&plugin, fs::Permissions::from_mode(0o755)).unwrap();
        plugin
    }

    /// The CLI, run in the project with the plugin directories first on `PATH`.
    pub fn command(&self) -> assert_cmd::Command {
        let mut entries = self.path.clone();
        if let Some(existing) = std::env::var_os("PATH") {
            entries.extend(std::env::split_paths(&existing));
        }
        let mut command = cargo_bin_cmd!("archmonitor");
        command
            .current_dir(self.project())
            .env("PATH", std::env::join_paths(entries).unwrap())
            .env_remove("ARCHMONITOR_PLUGIN_TIMEOUT");
        command
    }
}
