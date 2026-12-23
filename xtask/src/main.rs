//! Thin Cargo launcher. Architecture analysis stays in `archmonitor check`.
//! This repository also runs rustfmt and Clippy before the self-check.
//!
//! The self-check runs the code of this checkout. `ARCHMONITOR_BIN` names
//! another binary to check with.

use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "check".to_string());
    if command != "check" && command != "archmonitor" {
        eprintln!("usage: cargo xtask [check]");
        return ExitCode::from(2);
    }

    match run_check() {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("{err}");
            ExitCode::from(2)
        }
    }
}

fn run_check() -> Result<u8, String> {
    run_fmt()?;
    run_clippy()?;
    run_archmonitor()
}

fn run_fmt() -> Result<(), String> {
    run_cargo(
        &["fmt", "--all", "--", "--check"],
        "cargo fmt --all -- --check",
    )
}

fn run_clippy() -> Result<(), String> {
    run_cargo(
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        "cargo clippy --workspace --all-targets --locked -- -D warnings",
    )
}

fn run_cargo(args: &[&str], label: &str) -> Result<(), String> {
    let status = Command::new("cargo")
        .args(args)
        .status()
        .map_err(|err| format!("failed to start {label}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed"))
    }
}

fn run_archmonitor() -> Result<u8, String> {
    let check = ["check", "--config", "archmonitor.yaml", "--fail-on", "warn"];
    let (mut command, label) = match configured_binary() {
        Some(binary) => {
            let label = binary.display().to_string();
            (Command::new(binary), label)
        }
        // An installed binary or an old build checks with yesterday's rules, so
        // Cargo builds the code that is here.
        None => {
            let mut cargo = Command::new("cargo");
            cargo.args(["run", "-p", "archmonitor-cli", "--bin", "archmonitor"]);
            cargo.args(["--locked", "--quiet", "--"]);
            (cargo, "cargo".to_string())
        }
    };
    let status = command
        .args(check)
        .status()
        .map_err(|err| format!("failed to start {label}: {err}"))?;
    Ok(exit_code(status.code()))
}

/// A process that a signal ended has no code. That is a tool error.
fn exit_code(code: Option<i32>) -> u8 {
    code.and_then(|code| u8::try_from(code).ok()).unwrap_or(2)
}

fn configured_binary() -> Option<PathBuf> {
    let configured = env::var("ARCHMONITOR_BIN").ok()?;
    if configured.is_empty() {
        None
    } else {
        Some(PathBuf::from(configured))
    }
}

#[cfg(test)]
mod tests {
    use super::exit_code;

    #[test]
    fn a_code_that_does_not_fit_is_a_tool_error() {
        assert_eq!(exit_code(Some(0)), 0);
        assert_eq!(exit_code(Some(1)), 1);
        assert_eq!(exit_code(Some(256)), 2);
        assert_eq!(exit_code(Some(-1)), 2);
        assert_eq!(exit_code(None), 2);
    }
}
