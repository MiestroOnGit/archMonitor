mod plugin;
mod registry;

use anyhow::{Context, Result};
use archmonitor_core::{
    detect_languages, init_project, render_report, CheckFacade, CheckOptions, InitOptions,
    OutputFormat, BUILTIN_RULE_IDS,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "archmonitor",
    version,
    about = "Architecture fitness checker",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Detect languages and write archmonitor.yaml plus archmonitor.exclude
    Init {
        /// Skip Gradle and CMake hook files
        #[arg(long)]
        no_hooks: bool,
    },
    /// Run architecture rules against the current project
    Check {
        /// Report format
        #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,
        /// Explicit config path
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Print the merged architecture graph
    Graph {
        /// Graph format
        #[arg(long, value_enum, default_value_t = GraphFormat::Json)]
        format: GraphFormat,
    },
    /// List built-in architecture rules
    Rules,
    /// List built-in languages and external plugins
    Languages,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum ReportFormat {
    Text,
    Json,
    Sarif,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum GraphFormat {
    Json,
    Dot,
}

impl From<ReportFormat> for OutputFormat {
    fn from(value: ReportFormat) -> Self {
        match value {
            ReportFormat::Text => OutputFormat::Text,
            ReportFormat::Json => OutputFormat::Json,
            ReportFormat::Sarif => OutputFormat::Sarif,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("archmonitor: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<u8> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Init { no_hooks } => run_init(!no_hooks),
        Commands::Check { format, config } => run_check(format.into(), config),
        Commands::Graph { format } => run_graph(format),
        Commands::Rules => {
            run_rules();
            Ok(0)
        }
        Commands::Languages => {
            run_languages();
            Ok(0)
        }
    }
}

fn run_init(add_hooks: bool) -> Result<u8> {
    let project_root = env::current_dir().context("failed to read current directory")?;
    let detected = detect_languages(&project_root);
    let result = init_project(&InitOptions {
        project_root,
        add_hooks,
    })?;

    if result.detected_languages.is_empty() && detected.is_empty() {
        println!("No languages detected.");
    } else {
        println!(
            "Detected languages: {}",
            result.detected_languages.join(", ")
        );
    }
    if !result.detected_build_files.is_empty() {
        println!(
            "Detected build files: {}",
            result.detected_build_files.join(", ")
        );
    }
    for path in &result.written {
        println!("Wrote {}", path.display());
    }
    if add_hooks {
        let wrote_gradle_or_cmake = result.written.iter().any(|path| {
            path.ends_with("archmonitor.gradle")
                || path.ends_with("ArchMonitor.cmake")
                || path.ends_with("archmonitor_run.cmake")
        });
        if wrote_gradle_or_cmake {
            println!("Wrote matching Gradle and CMake hooks when those build files were detected.");
        }
        if result
            .detected_build_files
            .iter()
            .any(|name| name == "Cargo.toml")
        {
            println!(
                "Cargo: run `cargo archmonitor` or `archmonitor check` after the CLI is on PATH."
            );
        }
    }
    println!("Run `archmonitor check` after editing the config.");
    Ok(0)
}

fn run_check(format: OutputFormat, config: Option<PathBuf>) -> Result<u8> {
    let options = check_options(format, config)?;
    let facade = CheckFacade::new(registry::frontends());
    let report = facade.check(&options)?;
    print!("{}", render_report(&report, format));
    if report.error_count() > 0 {
        Ok(1)
    } else {
        Ok(0)
    }
}

fn run_graph(format: GraphFormat) -> Result<u8> {
    let options = check_options(OutputFormat::Json, None)?;
    let facade = CheckFacade::new(registry::frontends());
    let rendered = match format {
        GraphFormat::Json => facade.graph_json(&options)?,
        GraphFormat::Dot => facade.graph_dot(&options)?,
    };
    println!("{rendered}");
    Ok(0)
}

fn run_rules() {
    for rule_id in BUILTIN_RULE_IDS {
        println!("{rule_id}\t{}", rule_summary(rule_id));
    }
}

fn run_languages() {
    for language in registry::registered_languages() {
        println!(
            "{}\t{}\t{}",
            language.id,
            language.extensions.join(","),
            language.origin
        );
    }
}

fn check_options(format: OutputFormat, config: Option<PathBuf>) -> Result<CheckOptions> {
    Ok(CheckOptions {
        project_root: env::current_dir().context("failed to read current directory")?,
        config_path: config,
        format,
    })
}

fn rule_summary(rule_id: &str) -> &'static str {
    match rule_id {
        "min_interface_implementations" => {
            "each contract must have at least N concrete implementations"
        }
        "max_package_width" => "a package may have at most N immediate children",
        "max_package_depth" => "package nesting from each source root may be at most N",
        "max_injected_dependencies" => "an injection site may take at most N collaborators",
        "package_dependency_direction" => {
            "named layers may depend only in the configured direction"
        }
        "no_package_cycles" => "packages may not form dependency cycles",
        "max_package_fan_out" => "a package may depend on at most N other packages",
        "no_internal_imports" => "other packages may use only a package's public entry points",
        "no_nested_types" => "types may not be declared inside another type or function",
        "no_production_depends_on_test" => "production packages may not depend on test packages",
        "forbidden_dependencies" => "configured package pairs may not depend on each other",
        "max_types_per_package" => "a package may contain at most N types",
        "max_types_per_file" => "a source file may declare at most N top-level types",
        "max_lines_per_file" => "a source file may have at most N lines",
        "max_function_lines" => "a function or method may have at most N lines",
        "max_nesting_depth" => "control-flow nesting inside a function may be at most N",
        "max_cyclomatic_complexity" => {
            "a function or method may have at most N cyclomatic complexity"
        }
        _ => "built-in architecture rule",
    }
}
