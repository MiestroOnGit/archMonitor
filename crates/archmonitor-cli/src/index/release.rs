//! Checksums of the release assets at the versions in tools.rs.

use super::plan::Tool;
use super::process::run;
use anyhow::{bail, ensure, Result};
use sha2::{Digest, Sha256};
use std::env::consts::{ARCH, OS};
#[cfg(unix)]
use std::fs;
use std::fs::File;
use std::io;
use std::path::Path;
use std::process::Command;

pub(super) fn install(tool: Tool, dir: &Path) -> Result<()> {
    let name = tool.name();
    let version = tool.version();
    let (release, digest) = match (tool, OS, ARCH) {
        (Tool::Java, "linux" | "macos", _) => (
            format!("scip-code/scip-java/releases/download/v{version}/scip-java-v{version}"),
            "6620a8f2af822ccfa23fbf8a852560edd05c3834dc8cf779ca507abce71586dc",
        ),
        (Tool::Clang, "linux", "x86_64") => (
            format!("sourcegraph/scip-clang/releases/download/v{version}/scip-clang-x86_64-linux"),
            "53921e32f4ac7f9aa2f333769fb8b3f694a1a4f7228a4ff0f92c4ce9019b55a2",
        ),
        (Tool::Clang, "macos", "aarch64") => (
            format!("sourcegraph/scip-clang/releases/download/v{version}/scip-clang-arm64-darwin"),
            "5e893be2aaa6af28f23990b843cbb4052e1a16a26204f0d6a4f8b58c45c2b626",
        ),
        (Tool::Rust, _, _) => rust_analyzer(version)?,
        _ => bail!("install {name} on PATH for {OS} {ARCH}"),
    };
    let dest = dir.join(name);
    let download = if tool == Tool::Rust {
        dir.join("rust-analyzer.gz")
    } else {
        dest.clone()
    };
    run(Command::new("curl")
        .current_dir(dir)
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "300",
            "--output",
        ])
        .arg(&download)
        .arg(format!("https://github.com/{release}")))?;
    let mut hash = Sha256::new();
    io::copy(&mut File::open(&download)?, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == digest,
        "checksum mismatch for {name} {version}"
    );
    if tool == Tool::Rust {
        run(Command::new("gzip")
            .current_dir(dir)
            .arg("-d")
            .arg(&download))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dest, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn rust_analyzer(version: &str) -> Result<(String, &'static str)> {
    let (target, digest) = match (OS, ARCH) {
        ("linux", "x86_64") if Path::new("/lib/ld-musl-x86_64.so.1").is_file() => (
            "unknown-linux-musl",
            "a3c3ce34d1063fc957e31af122abe97e200a6802061afd9361e5a685f491fb0e",
        ),
        ("linux", "x86_64") => (
            "unknown-linux-gnu",
            "2611c78a21cddfc3f7e8755783b1d984b81f4cf23f5cfec70a4f3a0378429578",
        ),
        ("linux", "aarch64") => (
            "unknown-linux-gnu",
            "8c44f363581353a47fe8d8f200548ee98526015c9e0d9e40480ef83a434c4a77",
        ),
        ("macos", "x86_64") => (
            "apple-darwin",
            "5111c8b7c93dffe7e0f6243c8b20ce2991bca8eefd3f2991750be56729fb0444",
        ),
        ("macos", "aarch64") => (
            "apple-darwin",
            "556215a084e400e6deb987b8709af36ccc06813c48188e417806e617a211eb44",
        ),
        _ => bail!("install rust-analyzer on PATH for {OS} {ARCH}"),
    };
    let asset = format!("rust-analyzer-{ARCH}-{target}.gz");
    Ok((
        format!("rust-lang/rust-analyzer/releases/download/{version}/{asset}"),
        digest,
    ))
}
