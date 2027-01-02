use crate::index::{prepare, Action};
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
use std::path::{Path, PathBuf};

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
pub struct ProjectArgs {
    /// Explicit config path. The current directory stays the project root
    #[arg(long)]
    config: Option<PathBuf>,
    /// Read a SCIP index for imports, implementations, injected types and unused code.
    /// Paths are relative to the current directory. Repeat for more indexes.
    #[arg(long, value_name = "FILE")]
    scip: Vec<PathBuf>,
}

#[derive(Args, Debug)]
pub struct CheckArgs {
    /// Report format
    #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
    format: ReportFormat,
    #[command(flatten)]
    project: ProjectArgs,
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
    /// Require file coverage and the project links needed by active checks
    #[arg(long)]
    require_scip_links: bool,
    /// Read the merge base snapshot written by archmonitor index --export
    #[arg(long, requires = "base", value_name = "DIR")]
    base_scip: Option<PathBuf>,
    /// With `--base`, accept findings that changed rules or new comments hide
    #[arg(long, requires = "base")]
    allow_loosened: bool,
}

#[derive(Default, Clone, Copy)]
struct LinkChecks {
    strict: bool,
    verbose: bool,
}
impl LinkChecks {
    fn facade(self) -> CheckFacade {
        CheckFacade::new(registry::frontends()).with_link_checks(self.strict, self.verbose)
    }
}

impl CheckArgs {
    fn links(&self) -> LinkChecks {
        LinkChecks {
            strict: self.require_scip_links,
            verbose: self.verbose,
        }
    }

    pub fn run(self) -> Result<u8> {
        let options = self.project.options()?;
        let report = match &self.base {
            Some(commit) => compare(
                &options,
                commit,
                self.allow_loosened,
                self.base_scip.as_deref(),
                self.links(),
            )?,
            None => self.check(&options)?,
        };
        self.print(&report)?;
        Ok(self.exit_code(&report))
    }

    fn check(&self, options: &CheckOptions) -> Result<CheckReport> {
        let mut report = run_facade(options, self.links())?;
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
            FailOn::Warn => {
                report.has_problems()
                    || (report.files_checked == 0 && report.manifests_checked == 0)
            }
            FailOn::Never => false,
        };
        u8::from(failed)
    }
}

/// Compare the project in the current directory with an old version of it.
pub fn compare_with(commit: &str) -> Result<CheckReport> {
    compare(
        &check_options(None)?,
        commit,
        false,
        None,
        LinkChecks::default(),
    )
}

fn compare(
    options: &CheckOptions,
    commit: &str,
    allow_loosened: bool,
    snapshot: Option<&Path>,
    links: LinkChecks,
) -> Result<CheckReport> {
    let old = OldVersion::unpack(options, commit)?;
    let Some(around) = old.project_around(options)? else {
        return compare_project(options, old, allow_loosened, snapshot, links);
    };
    let old_around = OldVersion::unpack(&around.options, commit)?;
    let mut report = compare_project(&around.options, old_around, allow_loosened, snapshot, links)?;
    report.notes.push(format!(
        "the base has its config in {}, so the check covers that project",
        around.options.project_root.display()
    ));
    if !around.covers_all() {
        around.add_uncovered(
            &mut report,
            compare_project(options, old, allow_loosened, None, links)?,
        );
    }
    Ok(report)
}

fn compare_project(
    options: &CheckOptions,
    mut old: OldVersion,
    allow_loosened: bool,
    snapshot: Option<&Path>,
    links: LinkChecks,
) -> Result<CheckReport> {
    let facade = links.facade();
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
    let action = crate::index::comparison_action(&facade, &base);
    let mut prepared = prepare(&mut options, &facade, action)?;
    let facade = prepared.comparison(facade, &options, &old, snapshot)?;
    let mut report = facade.check_change(&options, &base)?;
    report.notes.extend(prepared.notes);
    Ok(report)
}

pub fn run_baseline(project: ProjectArgs, strict: bool) -> Result<u8> {
    let options = project.options()?;
    let report = run_facade(
        &options,
        LinkChecks {
            strict,
            verbose: false,
        },
    )?;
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

fn run_facade(options: &CheckOptions, links: LinkChecks) -> Result<CheckReport> {
    let mut options = options.clone();
    let facade = links.facade();
    let prepared = prepare(&mut options, &facade, Action::Refresh)?;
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

pub fn check_options(config: Option<PathBuf>) -> Result<CheckOptions> {
    ProjectArgs {
        config,
        scip: Vec::new(),
    }
    .options()
}

impl ProjectArgs {
    /// Resolve command-line paths before looking for a config above the current directory.
    pub fn options(&self) -> Result<CheckOptions> {
        let current = env::current_dir().context("failed to read current directory")?;
        let scip_indexes = self.scip.iter().map(|path| current.join(path)).collect();
        let (project_root, config_path) = match &self.config {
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
            scip_indexes,
        })
    }
}
