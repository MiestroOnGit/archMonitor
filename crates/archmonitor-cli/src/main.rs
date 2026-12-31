mod agent;
mod check;
mod git;
mod index;
mod old_version;
mod output;
mod plugin;
mod registry;
mod temporary;

use agent::{run_active_rules, AllowsArgs, HookArgs, SetupArgs, TELL_THE_PERSON};
use anyhow::{Context, Result};
use archmonitor_core::{
    config_schema, detect_languages, init_project, rule_summary, ConfigFormat, InitOptions,
    BUILTIN_RULE_IDS,
};
use check::{check_options, run_baseline, CheckArgs, ProjectArgs};
use clap::{Parser, Subcommand, ValueEnum};
use output::write_out;
use rayon::ThreadPoolBuilder;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread::{self, JoinHandle};

#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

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
    /// Detect languages and write a config plus archmonitor.exclude
    Init {
        /// Skip Gradle and CMake hook files
        #[arg(long)]
        no_hooks: bool,
        /// Format of the config file
        #[arg(long, value_enum, default_value_t = InitFormat::Yaml)]
        format: InitFormat,
    },
    /// Run architecture rules against the current project
    Check(CheckArgs),
    /// Build SCIP indexes and enable automatic refresh in this trusted checkout.
    /// May install tools and run project build scripts.
    Index {
        /// Write a portable SCIP snapshot into a new directory for check --base-scip
        #[arg(long, value_name = "DIR")]
        export: Option<PathBuf>,
        /// Explicit config path
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Accept the current findings, so later checks report only new ones
    Baseline {
        #[command(flatten)]
        project: ProjectArgs,
        /// Require file coverage and the project links needed by active checks
        #[arg(long)]
        require_scip_links: bool,
    },
    /// Print the JSON Schema of the config file
    Schema,
    /// Print the merged architecture graph without refreshing SCIP indexes
    Graph {
        /// Graph format
        #[arg(long, value_enum, default_value_t = GraphFormat::Json)]
        format: GraphFormat,
        #[command(flatten)]
        project: ProjectArgs,
        /// Add the tokens of each file to the JSON
        #[arg(long)]
        tokens: bool,
    },
    /// List built-in architecture rules
    Rules {
        /// Print the rules that are on in this project, with their settings
        #[arg(long)]
        active: bool,
        /// With `--active`, a file or directory to print the rules of
        #[arg(requires = "active")]
        path: Option<String>,
        /// Explicit config path
        #[arg(long, requires = "active")]
        config: Option<PathBuf>,
    },
    /// Ask about a proposed dependency without refreshing SCIP indexes
    Allows(AllowsArgs),
    /// Tell coding agents how to use archMonitor in this project
    AgentSetup(SetupArgs),
    /// Check a change when a coding agent wants to finish. Claude Code calls this
    AgentHook(HookArgs),
    /// List built-in languages and external plugins
    Languages,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum GraphFormat {
    Json,
    Dot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum InitFormat {
    Yaml,
    Toml,
}

impl From<InitFormat> for ConfigFormat {
    fn from(format: InitFormat) -> Self {
        match format {
            InitFormat::Yaml => Self::Yaml,
            InitFormat::Toml => Self::Toml,
        }
    }
}

/// The frontends walk syntax trees by recursion, and generated code nests
/// thousands of levels deep. The main thread has 8 MB on Linux and 1 MB on
/// Windows. Memory that is reserved here but not touched costs nothing.
const STACK_SIZE: usize = 256 << 20;

/// Stack of each thread that parses and scores files, which would get 2 MB.
const WORKER_STACK_SIZE: usize = 64 << 20;

fn main() -> ExitCode {
    let worker = thread::Builder::new().stack_size(STACK_SIZE).spawn(run);
    let result = match worker.map(JoinHandle::join) {
        Ok(Ok(result)) => result,
        // The panic message is already on standard error.
        Ok(Err(_)) => return ExitCode::from(failure()),
        // The system may refuse such a thread. Most projects need far less.
        Err(_) => run(),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("archmonitor: {err:#}");
            ExitCode::from(failure())
        }
    }
}

/// The exit code of a run that did not work. Claude Code takes 2 from its hook as an
/// order to go on, and the agent cannot repair this.
fn failure() -> u8 {
    let is_hook = env::args_os().nth(1).is_some_and(|arg| arg == "agent-hook");
    if is_hook {
        TELL_THE_PERSON
    } else {
        2
    }
}

fn run() -> Result<u8> {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        // This is also how `--help` ends, which is no failure.
        Err(error) if error.use_stderr() => {
            error.print().context("failed to print the usage")?;
            return Ok(failure());
        }
        Err(error) => error.exit(),
    };
    with_workers(|| run_command(cli.command))
}

fn run_command(command: Commands) -> Result<u8> {
    match command {
        Commands::Init { no_hooks, format } => run_init(!no_hooks, format.into()),
        Commands::Check(args) => args.run(),
        Commands::Index { config, export } => index::run(check_options(config)?, export),
        Commands::Baseline {
            project,
            require_scip_links,
        } => run_baseline(project, require_scip_links),
        Commands::Graph {
            format,
            project,
            tokens,
        } => run_graph(format, project, tokens),
        Commands::Schema => {
            print!("{}", config_schema());
            Ok(0)
        }
        Commands::Rules {
            active: true,
            path,
            config,
        } => run_active_rules(path, config),
        Commands::Rules { .. } => {
            run_rules()?;
            Ok(0)
        }
        Commands::Allows(args) => args.run(),
        Commands::AgentSetup(args) => args.run(),
        Commands::AgentHook(args) => args.run(),
        Commands::Languages => {
            run_languages()?;
            Ok(0)
        }
    }
}

/// Run on worker threads, or on this thread alone in a container that limits
/// threads or memory.
fn with_workers(work: impl FnOnce() -> Result<u8> + Send) -> Result<u8> {
    let workers = ThreadPoolBuilder::new().stack_size(WORKER_STACK_SIZE);
    if let Ok(pool) = workers.build() {
        return pool.install(work);
    }
    let this_thread = ThreadPoolBuilder::new().num_threads(1).use_current_thread();
    this_thread
        .build_global()
        .context("failed to start worker threads")?;
    work()
}

fn run_init(add_hooks: bool, format: ConfigFormat) -> Result<u8> {
    let project_root = env::current_dir().context("failed to read current directory")?;
    let detected = detect_languages(&project_root);
    let result = init_project(&InitOptions {
        project_root,
        add_hooks,
        format,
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
    if result
        .detected_languages
        .iter()
        .any(|name| name == "csharp")
    {
        println!(".NET: run `archmonitor check` once the CLI is on PATH.");
    }
    println!("Run `archmonitor check` after editing the config.");
    Ok(0)
}

fn run_graph(format: GraphFormat, project: ProjectArgs, tokens: bool) -> Result<u8> {
    let rendered = index::query(project.options()?, |facade, options| match format {
        GraphFormat::Json => facade.graph_json(options, tokens),
        GraphFormat::Dot => facade.graph_dot(options),
    })?;
    write_out(&format!("{rendered}\n"))?;
    Ok(0)
}

fn run_rules() -> Result<()> {
    let line = |rule_id: &&str| format!("{rule_id}\t{}\n", rule_summary(rule_id));
    write_out(&BUILTIN_RULE_IDS.iter().map(line).collect::<String>())
}

fn run_languages() -> Result<()> {
    let mut lines = String::new();
    for language in registry::registered_languages()? {
        let extensions = language.extensions.join(",");
        lines.push_str(&format!(
            "{}\t{extensions}\t{}\n",
            language.id, language.origin
        ));
    }
    write_out(&lines)
}
