//! Commands for coding agents: ask before a change, and check after it.

mod hook;
mod paths;
mod setup;

pub use hook::{HookArgs, TELL_THE_PERSON};
pub use setup::SetupArgs;

use crate::check::{check_options, ProjectArgs};
use crate::index;
use crate::output::write_out;
use crate::registry;
use anyhow::Result;
use archmonitor_core::{
    render_report, CheckFacade, CheckReport, OutputFormat, Question, Target, TextDetail,
};
use clap::Args;
use paths::named;
use std::path::PathBuf;

#[derive(Args, Debug)]
pub struct AllowsArgs {
    /// Package or file that would get the import, by its name or path
    from: String,
    /// Package or file that it would use. A new one goes by its path
    #[arg(required_unless_present = "external")]
    to: Option<String>,
    /// Ask about a library instead
    #[arg(long, value_name = "LIBRARY", conflicts_with = "to")]
    external: Option<String>,
    #[command(flatten)]
    project: ProjectArgs,
}

impl AllowsArgs {
    pub fn run(self) -> Result<u8> {
        let options = self.project.options()?;
        let target = match (self.to, self.external) {
            (_, Some(library)) => Target::Library(library),
            (to, None) => Target::Project(named(&options, &to.unwrap_or_default())),
        };
        let question = Question {
            from: named(&options, &self.from),
            target,
        };
        let answer = index::query(options, |facade, options| facade.allows(options, &question))?;
        if answer.findings.is_empty() {
            write_out(&format!("yes: {} may use {}\n", answer.from, answer.to))?;
            return Ok(0);
        }
        let report = CheckReport {
            findings: answer.findings,
            ..CheckReport::default()
        };
        let rendered = render_report(&report, OutputFormat::Text, TextDetail::Findings);
        // The last line counts the files of a whole check.
        let (findings, _) = rendered.trim_end().rsplit_once('\n').unwrap_or_default();
        write_out(&format!(
            "no: {} may not use {}\n{findings}\n",
            answer.from, answer.to
        ))?;
        Ok(1)
    }
}

pub fn run_active_rules(path: Option<String>, config: Option<PathBuf>) -> Result<u8> {
    let options = check_options(config)?;
    let path = path.map(|path| named(&options, &path));
    let path = path.map(|path| PathBuf::from(path.path.unwrap_or(path.name)));
    let facade = CheckFacade::new(registry::frontends());
    let rules = facade.active_rules(&options, path.as_deref())?;
    write_out(&rules)?;
    Ok(0)
}
