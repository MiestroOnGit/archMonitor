//! Cargo subcommand launcher. `cargo archmonitor` execs `archmonitor check`.

use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("archmonitor") {
        args.remove(0);
    }
    if args.is_empty() || args.first().is_some_and(|arg| arg.starts_with('-')) {
        args.insert(0, "check".to_string());
    }

    let binary = resolve_binary();
    match Command::new(&binary).args(&args).status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(2) as u8),
        Err(err) => {
            eprintln!("failed to start {}: {err}", binary.display());
            ExitCode::from(2)
        }
    }
}

fn resolve_binary() -> PathBuf {
    if let Ok(configured) = env::var("ARCHMONITOR_BIN") {
        if !configured.is_empty() {
            return PathBuf::from(configured);
        }
    }
    if let Ok(current) = env::current_exe() {
        if let Some(dir) = current.parent() {
            let sibling = dir.join("archmonitor");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            let candidate = dir.join("archmonitor");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    if let Ok(target_dir) = env::var("CARGO_TARGET_DIR") {
        if !target_dir.is_empty() {
            for profile in ["release", "debug"] {
                let candidate = PathBuf::from(&target_dir).join(profile).join("archmonitor");
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    for candidate in ["target/release/archmonitor", "target/debug/archmonitor"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from("archmonitor")
}
