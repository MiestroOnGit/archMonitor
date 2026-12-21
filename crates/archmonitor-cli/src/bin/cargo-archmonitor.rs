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
    if let Some(configured) = configured_binary() {
        return configured;
    }
    if let Some(sibling) = sibling_binary() {
        return sibling;
    }
    if let Some(from_path) = binary_on_path() {
        return from_path;
    }
    if let Some(from_target) = binary_in_target_dir() {
        return from_target;
    }
    local_binary().unwrap_or_else(|| PathBuf::from(binary_name()))
}

fn configured_binary() -> Option<PathBuf> {
    let configured = env::var("ARCHMONITOR_BIN").ok()?;
    if configured.is_empty() {
        None
    } else {
        Some(PathBuf::from(configured))
    }
}

fn sibling_binary() -> Option<PathBuf> {
    let current = env::current_exe().ok()?;
    let sibling = current.parent()?.join(binary_name());
    sibling.is_file().then_some(sibling)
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
