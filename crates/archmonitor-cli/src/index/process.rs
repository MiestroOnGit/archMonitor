use crate::temporary::TemporaryDirectory;
use anyhow::{bail, Context, Result};
use std::io::{Read, Seek, SeekFrom};
use std::process::{Command, Stdio};
use std::{env, fs::File};

/// Keep installer and compiler logs out of JSON and SARIF, even on failure.
/// A build can print megabytes. Keep just the tail for the error message.
pub(super) fn run(command: &mut Command) -> Result<()> {
    let temp = TemporaryDirectory::create_in(&env::temp_dir())?;
    let mut log = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(temp.path().join("log"))?;
    let status = command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .status()
        .with_context(|| format!("cannot run {}", command.get_program().to_string_lossy()))?;
    if !status.success() {
        let start = log.metadata()?.len().saturating_sub(2048);
        log.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        log.read_to_end(&mut tail)?;
        bail!(
            "{} failed ({status}): {}",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&tail).trim()
        );
    }
    Ok(())
}
