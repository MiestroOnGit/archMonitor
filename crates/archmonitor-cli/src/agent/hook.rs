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
        let mut reported = Reported::before(&input, &self.base);
        let report = match compare_with(&self.base) {
            Ok(report) => report,
            // The agent cannot repair the setup of the check.
            Err(error) => {
                // Nobody knows what it fixes in the meantime.
                reported.forget();
                eprintln!("archmonitor: {error:#}");
                return Ok(TELL_THE_PERSON);
            }
        };
        let new = reported.new_in(&report);
        let is_remembered = reported.add(&report).is_ok();
        if report.error_count() == 0 {
            return Ok(0);
        }
        // Without a memory, nothing but the mark of Claude Code stops the next attempt.
        let was_sent_back = was_sent_back(&input);
        if new.error_count() == 0 || (was_sent_back && !is_remembered) {
            print_problems(&report);
            return Ok(TELL_THE_PERSON);
        }
        print_problems(&new);
        let earlier = report.error_count() - new.error_count();
        if earlier > 0 {
            eprintln!("{earlier} error(s) that you got before are still there.");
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

/// Claude Code sets this while the agent works because of this hook.
fn was_sent_back(input: &Value) -> bool {
    input["stop_hook_active"].as_bool().unwrap_or(false)
}

fn print_problems(report: &CheckReport) {
    let report = render_report(report, OutputFormat::Text, TextDetail::Findings);
    eprint!("archMonitor found problems in this change:\n{report}");
}
