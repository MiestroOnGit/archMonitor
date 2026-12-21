//! Thin Cargo launcher. Architecture analysis stays in `archmonitor check`.
//! This repository also runs rustfmt and Clippy before the self-check.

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
    if let Some(binary) = resolve_binary() {
        let status = Command::new(&binary)
            .args(["check", "--config", "archmonitor.yaml"])
            .status()
            .map_err(|err| format!("failed to start {}: {err}", binary.display()))?;
        return Ok(status.code().unwrap_or(2) as u8);
    }

    let status = Command::new("cargo")
        .args([
            "run",
            "-p",
            "archmonitor-cli",
            "--bin",
            "archmonitor",
            "--quiet",
            "--",
            "check",
            "--config",
            "archmonitor.yaml",
        ])
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    Ok(status.code().unwrap_or(2) as u8)
}

fn resolve_binary() -> Option<PathBuf> {
    if let Some(configured) = configured_binary() {
        return Some(configured);
    }
    if let Some(from_path) = binary_on_path() {
        return Some(from_path);
    }
    if let Some(from_target) = binary_in_target_dir() {
        return Some(from_target);
    }
    local_binary()
}

fn configured_binary() -> Option<PathBuf> {
    let configured = env::var("ARCHMONITOR_BIN").ok()?;
    if configured.is_empty() {
        None
    } else {
        Some(PathBuf::from(configured))
    }
}

fn binary_on_path() -> Option<PathBuf> {
    let path = env::var("PATH").ok()?;
    env::split_paths(&path)
        .map(|dir| dir.join(binary_name()))
        .find(|candidate| candidate.is_file())
}

fn binary_in_target_dir() -> Option<PathBuf> {
    let target_dir = env::var("CARGO_TARGET_DIR").ok()?;
    if target_dir.is_empty() {
        return None;
    }
    ["release", "debug"].into_iter().find_map(|profile| {
        let candidate = PathBuf::from(&target_dir).join(profile).join(binary_name());
        candidate.is_file().then_some(candidate)
    })
}

fn local_binary() -> Option<PathBuf> {
    [
        PathBuf::from("target/release").join(binary_name()),
        PathBuf::from("target/debug").join(binary_name()),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

fn binary_name() -> &'static str {
    if cfg!(windows) {
        "archmonitor.exe"
    } else {
        "archmonitor"
    }
}
