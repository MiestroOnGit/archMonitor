use crate::output::write_out;
use crate::registry;
use anyhow::{Context, Result};
use archmonitor_core::{
    find_project_root, render_report, Baseline, BaselineError, CheckFacade, CheckOptions,
    CheckReport, OutputFormat, TextDetail,
};
use clap::{Args, ValueEnum};
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum ReportFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum FailOn {
    /// Exit 1 only for error-severity findings
    Error,
    /// Exit 1 for any finding or parse diagnostic, and when no source file matched
    Warn,
    /// Exit 0 whenever the check itself completes
    Never,
}

#[derive(Args, Debug)]
pub struct CheckArgs {
    /// Report format
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,
    /// Explicit config path. The current directory stays the project root
    #[arg(long)]
    config: Option<PathBuf>,
    /// Write the report to a file and print the text report as well
    #[arg(long, short)]
    output: Option<PathBuf>,
    /// Lowest severity that makes the exit code 1
    #[arg(long, value_enum, default_value_t = FailOn::Error)]
    fail_on: FailOn,
    /// Report findings that the baseline accepts
    #[arg(long)]
    no_baseline: bool,
    /// List every external and unresolved import, and every excluded directory and
    /// source file, in the text report
    #[arg(long, short)]
    verbose: bool,
}

impl CheckArgs {
    pub fn run(self) -> Result<u8> {
        let options = check_options(self.config.clone())?;
        let mut report = run_facade(&options)?;
        if !self.no_baseline {
            if let Some(baseline) = Baseline::load(&baseline_path(&options)?)? {
                baseline.apply(&mut report);
            }
        }
        self.print(&report)?;
        Ok(self.exit_code(&report))
    }

    fn print(&self, report: &CheckReport) -> Result<()> {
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
        let rendered = render_report(report, format, detail);
        let Some(path) = &self.output else {
            return write_out(&rendered);
        };
        fs::write(path, rendered)
            .with_context(|| format!("failed to write report {}", path.display()))?;
        write_out(&render_report(report, OutputFormat::Text, detail))
    }

    fn exit_code(&self, report: &CheckReport) -> u8 {
        let failed = match self.fail_on {
            FailOn::Error => report.error_count() > 0,
            // A check that read no source file is no proof that the code is fine.
            FailOn::Warn => {
                report.error_count() + report.warn_count() > 0 || report.files_checked == 0
            }
            FailOn::Never => false,
        };
        u8::from(failed)
    }
}

pub fn run_baseline(config: Option<PathBuf>) -> Result<u8> {
    let options = check_options(config)?;
    let report = run_facade(&options)?;
    let path = baseline_path(&options)?;
    let (baseline, kept) = match Baseline::load(&path) {
        Ok(Some(old)) => old.renewed(&report.findings, report.baseline_growth),
        // One that cannot be read is replaced.
        Ok(None) | Err(BaselineError::Parse { .. }) => {
            (Baseline::from_findings(&report.findings), 0)
        }
        Err(error) => return Err(error.into()),
    };
    baseline.save(&path)?;
    println!(
        "Wrote {} finding(s) to {}",
        report.findings.len(),
        path.display()
    );
    if kept > 0 {
        println!(
            "Kept the earlier value of {kept} finding(s) that got worse; delete the file first to record the current ones"
        );
    }
    Ok(0)
}

fn run_facade(options: &CheckOptions) -> Result<CheckReport> {
    Ok(CheckFacade::new(registry::frontends()).check(options)?)
}

/// The baseline lies beside the config, whether `--config` names it or not.
fn baseline_path(options: &CheckOptions) -> Result<PathBuf> {
    let config = match &options.config_path {
        Some(config) => config.clone(),
        None => find_project_root(&options.project_root)?.1,
    };
    Ok(Baseline::path_for(&config))
}

/// Resolve the project root and config. Without `--config`, a subdirectory of
/// the project works too. The check then looks for the config of the project
/// root itself, and so names a TOML config that a YAML one hides.
pub fn check_options(config: Option<PathBuf>) -> Result<CheckOptions> {
    let current = env::current_dir().context("failed to read current directory")?;
    let (project_root, config_path) = match config {
        Some(config) => {
            let config = current.join(config);
            (current, Some(config))
        }
        None => (find_project_root(&current)?.0, None),
    };
    Ok(CheckOptions {
        project_root,
        config_path,
        format: OutputFormat::Text,
    })
}
