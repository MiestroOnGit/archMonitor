//! The findings that an agent got already, in a temporary file of its session.

use anyhow::Result;
use archmonitor_core::{Baseline, CheckReport, Growth};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Reported {
    path: PathBuf,
    /// One for each time that the hook ran.
    runs: Vec<Baseline>,
}

impl Reported {
    /// The findings of a session. The file name takes only an id that fits in one.
    pub fn of_session(id: &str) -> Option<Self> {
        let is_plain = |ch: char| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_';
        if id.is_empty() || id.len() > 100 || !id.chars().all(is_plain) {
            return None;
        }
        let path = env::temp_dir().join(format!("archmonitor-agent-{id}.json"));
        let text = fs::read_to_string(&path).unwrap_or_default();
        let runs = serde_json::from_str(&text).unwrap_or_default();
        Some(Self { path, runs })
    }

    /// Whether `report` has an error that no earlier run had. One that only got
    /// worse is not new.
    pub fn lacks_an_error_of(&self, report: &CheckReport) -> bool {
        let mut report = CheckReport {
            findings: report.findings.clone(),
            baseline_growth: Growth::Any,
            ..CheckReport::default()
        };
        self.runs.iter().for_each(|run| run.apply(&mut report));
        report.error_count() > 0
    }

    /// Remember the findings of `report`. Those of earlier runs count only while the
    /// agent works on them, so that one which comes back later is new.
    pub fn add(&mut self, report: &CheckReport, keep_earlier: bool) -> Result<()> {
        if !keep_earlier {
            self.runs.clear();
        }
        self.runs.push(Baseline::from_findings(&report.findings));
        let text = serde_json::to_string(&self.runs)?;
        create_private(&self.path)?.write_all(text.as_bytes())?;
        Ok(())
    }
}

/// Other users of the machine cannot read the names of the code in it.
#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    options.open(path)
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).open(path)
}
