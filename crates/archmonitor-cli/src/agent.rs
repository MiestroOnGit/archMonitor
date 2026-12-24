//! Commands for coding agents: ask before a change, and check after it.

mod hook;
mod setup;

pub use hook::HookArgs;
pub use setup::SetupArgs;

use crate::check::check_options;
use crate::output::write_out;
use crate::registry;
use anyhow::Result;
use archmonitor_core::{
    render_report, CheckFacade, CheckOptions, CheckReport, OutputFormat, Question, Target,
    TextDetail,
};
use clap::Args;
use std::env;
use std::path::{Path, PathBuf};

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
    /// Explicit config path
    #[arg(long)]
    config: Option<PathBuf>,
}

impl AllowsArgs {
    pub fn run(self) -> Result<u8> {
        let options = check_options(self.config)?;
        let target = match (self.to, self.external) {
            (_, Some(library)) => Target::Library(library),
            (to, None) => Target::Project(from_root(&options, &to.unwrap_or_default())),
        };
        let question = Question {
            from: from_root(&options, &self.from),
            target,
        };
        let answer = CheckFacade::new(registry::frontends()).allows(&options, &question)?;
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
    let path = path.map(|path| from_root(&options, &path));
    let path = path.as_deref().map(Path::new);
    let rules = CheckFacade::new(registry::frontends()).active_rules(&options, path)?;
    write_out(&rules)?;
    Ok(0)
}

/// A path below the current directory, as seen from the project root. Anything else
/// stays as it is.
fn from_root(options: &CheckOptions, name: &str) -> String {
    let relative = || {
        let path = env::current_dir().ok()?.join(name).canonicalize().ok()?;
        let root = options.project_root.canonicalize().ok()?;
        let path = path.strip_prefix(root).ok()?;
        Some(path.to_string_lossy().replace('\\', "/"))
    };
    match relative() {
        Some(path) if path.is_empty() => ".".into(),
        Some(path) => path,
        None => name.trim_end_matches('/').to_string(),
    }
}
