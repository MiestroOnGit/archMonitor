mod reported;

use crate::check::compare_with;
use anyhow::Result;
use archmonitor_core::{render_report, CheckReport, OutputFormat, TextDetail};
use clap::Args;
use reported::Reported;
use serde_json::Value;
use std::io::{self, IsTerminal, Read};

/// Claude Code sends the agent back to work on this exit code only, and shows the
/// standard error output to it.
const KEEP_WORKING: u8 = 2;

/// Any other exit code lets the agent finish, and shows the output to the person.
pub const TELL_THE_PERSON: u8 = 1;

#[derive(Args, Debug)]
pub struct HookArgs {
    /// Commit to compare with, as in `check --base`
    #[arg(long, value_name = "COMMIT", default_value = "origin/main")]
    base: String,
}

impl HookArgs {
    pub fn run(self) -> Result<u8> {
        let input = serde_json::from_str(&read_input()).unwrap_or_default();
        let report = match compare_with(&self.base) {
            Ok(report) => report,
            // The agent cannot repair the setup of the check.
            Err(error) => {
                eprintln!("archmonitor: {error:#}");
                return Ok(TELL_THE_PERSON);
            }
        };
        let has_new_errors = has_new_errors(&input, &report);
        if report.error_count() == 0 {
            return Ok(0);
        }
        let report = render_report(&report, OutputFormat::Text, TextDetail::Findings);
        eprint!("archMonitor found problems in this change:\n{report}");
        if !has_new_errors {
            return Ok(TELL_THE_PERSON);
        }
        eprintln!("Fix the code. Do not change the rules, the baseline, or add ignore comments for this. If a finding cannot be fixed, say so.");
        Ok(KEEP_WORKING)
    }
}

/// The JSON that Claude Code writes to a hook. A person who tries the command in a
/// terminal has none.
fn read_input() -> String {
    let mut input = String::new();
    if !io::stdin().is_terminal() {
        // Without it, this counts as a first attempt.
        let _ = io::stdin().read_to_string(&mut input);
    }
    input
}

/// Whether the report has errors that the agent did not get yet. It gets each one
/// once, because an agent that cannot fix a finding would never finish.
fn has_new_errors(input: &Value, report: &CheckReport) -> bool {
    // Claude Code sets this while the agent works because of this hook.
    let was_sent_back = input["stop_hook_active"].as_bool().unwrap_or(false);
    let session = input["session_id"].as_str().and_then(Reported::of_session);
    let Some(mut reported) = session else {
        return report.error_count() > 0 && !was_sent_back;
    };
    let has_new = reported.lacks_an_error_of(report);
    match reported.add(report, was_sent_back) {
        Ok(()) => has_new,
        // Nothing would stop the next attempt.
        Err(_) => has_new && !was_sent_back,
    }
}
