//! Thin Cargo launcher. Architecture analysis stays in `archmonitor check`.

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
    if let Ok(configured) = env::var("ARCHMONITOR_BIN") {
        if !configured.is_empty() {
            return Some(PathBuf::from(configured));
        }
    }
    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            let candidate = dir.join("archmonitor");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(target_dir) = env::var("CARGO_TARGET_DIR") {
        if !target_dir.is_empty() {
            for profile in ["release", "debug"] {
                let candidate = PathBuf::from(&target_dir).join(profile).join("archmonitor");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    for candidate in ["target/release/archmonitor", "target/debug/archmonitor"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}
