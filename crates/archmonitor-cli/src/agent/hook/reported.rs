//! The findings that an agent got already, in a temporary file of its session.

use super::was_sent_back;
use crate::check::check_options;
use anyhow::{Context, Result};
use archmonitor_core::{Baseline, CheckReport, Growth};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;

/// The agent gets each finding once, because one that cannot fix a finding would never
/// finish.
pub struct Reported {
    /// `None` when Claude Code names no session.
    path: Option<PathBuf>,
    /// `None` when nothing is known about earlier runs.
    memory: Option<Memory>,
    was_sent_back: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Memory {
    /// What the last run found.
    last: Baseline,
    /// What any run found since the agent wanted to finish for the first time.
    in_this_turn: Baseline,
}

impl Reported {
    /// What the hook reported until now. Each check of a session has its own file.
    pub fn before(input: &Value, base: &str) -> Self {
        let path = input["session_id"]
            .as_str()
            .and_then(|id| file_for(id, base));
        let text = path.as_ref().and_then(|path| fs::read_to_string(path).ok());
        Self {
            memory: text.and_then(|text| serde_json::from_str(&text).ok()),
            path,
            was_sent_back: was_sent_back(input),
        }
    }

    /// The findings of `report` that the agent did not get yet. One that only got worse
    /// is not new. In a later turn, one that was fixed and comes back is.
    pub fn new_in(&self, report: &CheckReport) -> CheckReport {
        let mut new = CheckReport {
            findings: report.findings.clone(),
            files_checked: report.files_checked,
            baseline_growth: Growth::Any,
            ..CheckReport::default()
        };
        match &self.memory {
            Some(memory) if self.was_sent_back => memory.in_this_turn.apply(&mut new),
            Some(memory) => memory.last.apply(&mut new),
            // It got something, and the file about that is gone.
            None if self.was_sent_back => new.findings.clear(),
            None => {}
        }
        // Both are about baselines that a person keeps.
        new.notes.clear();
        new.baselined = 0;
        new
    }

    pub fn add(&mut self, report: &CheckReport) -> Result<()> {
        let path = self.path.as_ref().context("the session has no name")?;
        let mut memory = self.memory.take().unwrap_or_default();
        let found = Baseline::from_findings(&report.findings);
        let earlier = std::mem::take(&mut memory.in_this_turn);
        memory.in_this_turn = if self.was_sent_back {
            earlier.or(&found)
        } else {
            found.clone()
        };
        memory.last = found;
        write_private(path, serde_json::to_string(&memory)?.as_bytes())?;
        Ok(())
    }

    pub fn forget(&mut self) {
        if let Some(path) = &self.path {
            // The file may not be there.
            let _ = fs::remove_file(path);
        }
    }
}

/// The file name takes only a session id that fits in one.
fn file_for(id: &str, base: &str) -> Option<PathBuf> {
    let is_plain = |ch: char| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_';
    if id.is_empty() || id.len() > 100 || !id.chars().all(is_plain) {
        return None;
    }
    // A session can have a hook for each of several projects.
    let mut check = DefaultHasher::new();
    // The agent can be in any directory of the project.
    let project = match check_options(None) {
        Ok(options) => options.project_root,
        Err(_) => env::current_dir().ok()?,
    };
    (project, base).hash(&mut check);
    let name = format!("archmonitor-agent-{id}-{:x}.json", check.finish());
    Some(env::temp_dir().join(name))
}

/// Replace the file, so that a link in its place leads nowhere.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let new = path.with_extension(format!("{}.tmp", process::id()));
    let written = create_private(&new).and_then(|mut file| file.write_all(contents));
    let done = written.and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

/// Other users of the machine cannot read the names of the code in it.
#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600).open(path)
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}
