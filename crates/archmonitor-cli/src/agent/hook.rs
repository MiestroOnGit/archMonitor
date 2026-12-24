use crate::check::compare_with;
use anyhow::Result;
use archmonitor_core::{render_report, OutputFormat, TextDetail};
use clap::Args;
use serde_json::Value;
use std::io::{self, IsTerminal, Read};

/// Claude Code sends the agent back to work on this exit code only, and shows the
/// standard error output to it.
const KEEP_WORKING: u8 = 2;

/// Any other exit code lets the agent finish, and shows the output to the person.
const TELL_THE_PERSON: u8 = 1;

#[derive(Args, Debug)]
pub struct HookArgs {
    /// Commit to compare with, as in `check --base`
    #[arg(long, value_name = "COMMIT", default_value = "origin/main")]
    base: String,
}

impl HookArgs {
    pub fn run(self) -> Result<u8> {
        let had_a_chance = is_second_attempt(&read_input());
        let report = match compare_with(&self.base) {
            Ok(report) => report,
            // The agent cannot repair the setup of the check.
            Err(error) => {
                eprintln!("archmonitor: {error:#}");
                return Ok(TELL_THE_PERSON);
            }
        };
        if report.error_count() == 0 {
            return Ok(0);
        }
        let report = render_report(&report, OutputFormat::Text, TextDetail::Findings);
        eprint!("archMonitor found problems in this change:\n{report}");
        if had_a_chance {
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

/// Whether this hook sent the agent back already. It does so once, because an agent
/// that cannot fix a finding would never finish.
fn is_second_attempt(input: &str) -> bool {
    let input: Value = serde_json::from_str(input).unwrap_or_default();
    input["stop_hook_active"].as_bool().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::is_second_attempt;

    #[test]
    fn only_the_mark_of_claude_code_makes_a_second_attempt() {
        assert!(is_second_attempt(r#"{"stop_hook_active": true}"#));
        for input in ["", "no json", "{}", r#"{"stop_hook_active": false}"#] {
            assert!(!is_second_attempt(input), "{input}");
        }
    }
}
