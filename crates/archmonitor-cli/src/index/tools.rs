//! Prefer the user's tools. Install missing ones outside the checkout, with a
//! separate directory for each version. A failed install never becomes visible.

use super::cache::lock_file;
use super::plan::{Job, Tool};
use super::process::run;
use super::release;
use crate::temporary::TemporaryDirectory;
use anyhow::{ensure, Context, Result};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust-analyzer",
            Self::TypeScript => "scip-typescript",
            Self::Python => "scip-python",
            Self::Go => "scip-go",
            Self::Dotnet => "scip-dotnet",
            Self::Java => "scip-java",
            Self::Clang => "scip-clang",
        }
    }

    pub fn version(self) -> &'static str {
        match self {
            Self::Rust => "2026-12-28",
            Self::TypeScript => "0.6.2",
            Self::Python => "0.6.8",
            Self::Go => "0.2.10",
            Self::Dotnet => "0.2.16",
            Self::Java => "0.14.2",
            Self::Clang => "0.4.3",
        }
    }

    fn entry(self) -> PathBuf {
        match self {
            Self::TypeScript => "node_modules/@sourcegraph/scip-typescript/dist/src/main.js".into(),
            Self::Python => "node_modules/@sourcegraph/scip-python/index.js".into(),
            _ => format!("{}{}", self.name(), env::consts::EXE_SUFFIX).into(),
        }
    }

    fn install(self, dir: &Path) -> Result<()> {
        let version = self.version();
        let mut installer = match self {
            Self::TypeScript | Self::Python => {
                let mut npm = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" });
                npm.args([
                    "install",
                    "--ignore-scripts",
                    "--no-audit",
                    "--no-fund",
                    "--no-save",
                    "--no-package-lock",
                    "--prefix",
                ])
                .arg(dir)
                .arg(format!("@sourcegraph/{}@{version}", self.name()));
                npm
            }
            Self::Go => {
                let mut go = Command::new("go");
                go.env("GOBIN", dir).arg("install").arg(format!(
                    "github.com/scip-code/scip-go/cmd/scip-go@v{version}"
                ));
                go
            }
            Self::Dotnet => {
                let mut dotnet = Command::new("dotnet");
                dotnet
                    .args([
                        "tool",
                        "install",
                        "scip-dotnet",
                        "--version",
                        version,
                        "--tool-path",
                    ])
                    .arg(dir);
                dotnet
            }
            _ => return release::install(self, dir),
        };
        run(installer.current_dir(dir))
    }

    fn install_in_cache(self, tools: &Path, dir: &Path) -> Result<()> {
        let temp = TemporaryDirectory::create_in(tools)?;
        self.install(temp.path())
            .with_context(|| format!("installing {} {}", self.name(), self.version()))?;
        ensure!(
            temp.path().join(self.entry()).is_file(),
            "{} was not installed",
            self.name()
        );
        // A damaged install may still have files other than the entry point.
        let old = TemporaryDirectory::create_in(tools)?;
        if dir.exists() {
            fs::rename(dir, old.path().join("incomplete"))?;
        }
        fs::rename(temp.path(), dir)?;
        Ok(())
    }

    fn command(self, cache: &Path) -> Result<Command> {
        let name = self.name();
        if let Some(path) = on_path(name) {
            return Ok(Command::new(path));
        }
        let tools = cache.join("tools");
        let dir = tools.join(format!("{name}-{}", self.version()));
        let entry = dir.join(self.entry());
        if !entry.is_file() {
            fs::create_dir_all(&tools)?;
            let _lock = lock_file(&tools.join(format!("{name}-{}.lock", self.version())))?;
            if !entry.is_file() {
                self.install_in_cache(&tools, &dir)?;
            }
        }
        if matches!(self, Self::Python | Self::TypeScript) {
            let mut node = Command::new("node");
            node.arg(entry);
            Ok(node)
        } else {
            Ok(Command::new(entry))
        }
    }
}

fn on_path(name: &str) -> Option<PathBuf> {
    let name = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

impl Job {
    pub fn generate(&self, cache: &Path, output: &Path, sources: &[PathBuf]) -> Result<()> {
        let mut command = self.tool.command(cache)?;
        command
            .current_dir(&self.directory)
            .env("ARCHMONITOR_INDEXING", "1");
        match self.tool {
            Tool::Rust => command.args(["scip", ".", "--output"]),
            Tool::TypeScript => {
                self.typescript(&mut command, output, sources)?;
                command.arg("--output")
            }
            Tool::Python => {
                let name = self
                    .directory
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                command
                    .arg("index")
                    .arg(format!("--project-name={name}"))
                    .args(["--project-version=local", "--output"])
            }
            Tool::Dotnet => {
                if env::var_os("DOTNET_ROLL_FORWARD").is_none() {
                    command.env("DOTNET_ROLL_FORWARD", "Major");
                }
                command.args(["index", "--output"])
            }
            Tool::Java => command.args(["index", "--output"]),
            Tool::Go => command.arg("--output"),
            Tool::Clang => {
                let db = if self.directory.join("compile_commands.json").is_file() {
                    "compile_commands.json"
                } else {
                    "build/compile_commands.json"
                };
                command
                    .arg(format!("--compdb-path={db}"))
                    .arg("--index-output-path")
            }
        };
        run(command.arg(output))
    }

    // --infer-tsconfig leaves a new tsconfig.json in the checkout.
    fn typescript(&self, command: &mut Command, output: &Path, sources: &[PathBuf]) -> Result<()> {
        command.arg("index");
        if self.directory.join("tsconfig.json").is_file() {
            return Ok(());
        }
        let js = self.directory.join("jsconfig.json");
        if js.is_file() {
            command.arg(js);
        } else {
            let config = output.with_file_name("tsconfig.json");
            let options = serde_json::json!({
                "compilerOptions": { "allowJs": true, "noEmit": true },
                "files": sources,
            });
            fs::write(&config, options.to_string())?;
            command.arg(config);
        }
        Ok(())
    }
}
