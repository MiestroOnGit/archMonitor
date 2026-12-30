use crate::old_version::OldVersion;
use crate::output::write_out;
use crate::registry;
use anyhow::{Context, Result};
use archmonitor_core::{
    find_project_root, render_report, Base, Baseline, BaselineError, CheckFacade, CheckOptions,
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
    /// Exit 1 for any finding or parse diagnostic, and when no source file matched.
    /// Findings of `weakened_tests` and `missed_edits` never count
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
    /// Report only what got worse since the branch left this commit, by its rules
    /// and by the current ones
    #[arg(long, value_name = "COMMIT", conflicts_with = "no_baseline")]
    base: Option<String>,
    /// SCIP index of the code for no_unused_code, besides those that the config names
    #[arg(long, value_name = "FILE")]
    scip: Vec<PathBuf>,
    /// With `--base`, accept findings that changed rules or new comments hide
    #[arg(long, requires = "base")]
    allow_loosened: bool,
}

impl CheckArgs {
    pub fn run(self) -> Result<u8> {
        let mut options = check_options(self.config.clone())?;
        options.scip_indexes = scip_indexes(&self.scip)?;
        let report = match &self.base {
            Some(commit) => compare(&options, commit, self.allow_loosened)?,
            None => self.check(&options)?,
        };
        self.print(&report)?;
        Ok(self.exit_code(&report))
    }

    fn check(&self, options: &CheckOptions) -> Result<CheckReport> {
        let mut report = run_facade(options)?;
        if !self.no_baseline {
            if let Some(baseline) = Baseline::load(&baseline_path(options)?)? {
                baseline.apply(&mut report);
            }
        }
        Ok(report)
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
            FailOn::Warn => report.has_problems() || report.files_checked == 0,
            FailOn::Never => false,
        };
        u8::from(failed)
    }
}

/// Compare the project in the current directory with an old version of it.
pub fn compare_with(commit: &str) -> Result<CheckReport> {
    compare(&check_options(None)?, commit, false)
}

fn compare(options: &CheckOptions, commit: &str, allow_loosened: bool) -> Result<CheckReport> {
    let old = OldVersion::unpack(options, commit)?;
    let Some(around) = old.project_around(options)? else {
        return compare_project(options, old, allow_loosened);
    };
    let old_around = OldVersion::unpack(&around.options, commit)?;
    let mut report = compare_project(&around.options, old_around, allow_loosened)?;
    report.notes.push(format!(
        "the base has its config in {}, so the check covers that project",
        around.options.project_root.display()
    ));
    if !around.covers_all() {
        around.add_uncovered(&mut report, compare_project(options, old, allow_loosened)?);
    }
    Ok(report)
}

fn compare_project(
    options: &CheckOptions,
    mut old: OldVersion,
    allow_loosened: bool,
) -> Result<CheckReport> {
    let facade = CheckFacade::new(registry::frontends());
    old.apply_filters(options, facade.frontends())?;
    old.add_ignored_files(options, facade.frontends())?;
    let base = Base {
        project_root: old.project_root()?,
        config_path: old.config_path(),
        renames: old.renames()?,
        history: old.history()?,
        allow_loosened,
    };
    let mut options = options.clone();
    let prepared = crate::index::prepare(&mut options, &facade, false)?;
    let mut report = facade.check_change(&options, &base)?;
    report.notes.extend(prepared.notes);
    Ok(report)
}

pub fn run_baseline(config: Option<PathBuf>, scip: &[PathBuf]) -> Result<u8> {
    let mut options = check_options(config)?;
    options.scip_indexes = scip_indexes(scip)?;
    let report = run_facade(&options)?;
    for note in &report.notes {
        eprintln!("note {note}");
    }
    let path = baseline_path(&options)?;
    let (baseline, kept) = match Baseline::load(&path) {
        Ok(Some(old)) => old.renewed(&report),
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
    let mut options = options.clone();
    let facade = CheckFacade::new(registry::frontends());
    let prepared = crate::index::prepare(&mut options, &facade, false)?;
    let mut report = facade.check(&options)?;
    report.notes.extend(prepared.notes);
    Ok(report)
}

/// The baseline lies beside the config, whether `--config` names it or not.
fn baseline_path(options: &CheckOptions) -> Result<PathBuf> {
    let config = match &options.config_path {
        Some(config) => config.clone(),
        None => find_project_root(&options.project_root)?.1,
    };
    Ok(Baseline::path_for(&config))
}

/// The indexes that the command line names, relative to the current directory.
fn scip_indexes(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let current = env::current_dir().context("failed to read current directory")?;
    Ok(paths.iter().map(|path| current.join(path)).collect())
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
        scip_indexes: Vec::new(),
    })
}
