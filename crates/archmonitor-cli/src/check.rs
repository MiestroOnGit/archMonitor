use crate::registry;
use anyhow::{Context, Result};
use archmonitor_core::{render_report, CheckFacade, CheckOptions, OutputFormat, TextDetail};
use clap::{Args, ValueEnum};
use std::env;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum ReportFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Args, Debug)]
pub struct CheckArgs {
    /// Report format
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,
    /// Explicit config path
    #[arg(long)]
    config: Option<PathBuf>,
    /// List every external and unresolved import in the text report
    #[arg(long, short)]
    verbose: bool,
}

impl CheckArgs {
    pub fn run(self) -> Result<u8> {
        let options = check_options(self.config)?;
        let report = CheckFacade::new(registry::frontends()).check(&options)?;
        let detail = if self.verbose {
            TextDetail::Verbose
        } else {
            TextDetail::Findings
        };
        let format = match self.format {
            ReportFormat::Text => OutputFormat::Text,
            ReportFormat::Json => OutputFormat::Json,
            ReportFormat::Sarif => OutputFormat::Sarif,
        };
        print!("{}", render_report(&report, format, detail));
        Ok(u8::from(report.error_count() > 0))
    }
}

pub fn check_options(config: Option<PathBuf>) -> Result<CheckOptions> {
    Ok(CheckOptions {
        project_root: env::current_dir().context("failed to read current directory")?,
        config_path: config,
        format: OutputFormat::Text,
    })
}
