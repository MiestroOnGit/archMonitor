//! Prepare indexes once, on the current checkout, before a check can read an
//! earlier version or a second set of rules.

mod cache;
mod plan;
mod process;
mod release;
mod tools;

use crate::registry;
use anyhow::{bail, ensure, Context, Result};
use archmonitor_core::{
    discover_files, load_config, CheckFacade, CheckOptions, LoadedConfig, ScipCoverage, ScipMode,
};
use archmonitor_plugin_api::SourceFile;
use cache::{fingerprint, Build, Cache};
use plan::Plan;
use std::env;
use std::fs::File;

#[derive(Default)]
pub(crate) struct Prepared {
    pub notes: Vec<String>,
    // A second check may replace the indexes once this one has read them.
    lock: Option<File>,
}

pub(crate) fn run(mut options: CheckOptions) -> Result<u8> {
    let facade = CheckFacade::new(registry::frontends());
    let prepared = prepare(&mut options, &facade, true)?;
    for note in prepared.notes {
        eprintln!("note {note}");
    }
    ensure!(
        !options.scip_indexes.is_empty(),
        "no SCIP index was generated"
    );
    for path in options.scip_indexes {
        println!("Wrote {}", path.display());
    }
    Ok(0)
}

pub(crate) fn prepare(
    options: &mut CheckOptions,
    facade: &CheckFacade,
    explicit: bool,
) -> Result<Prepared> {
    let mut prepared = Prepared::default();
    let root = &options.project_root;
    let cache = Cache::for_root(root);
    let managed = cache.as_ref().is_some_and(|c| c.project.is_dir());
    let generate = explicit || managed;
    if !generate && !root.join("index.scip").is_file() {
        return Ok(prepared);
    }
    let mut config = load_config(root, options.config_path.as_deref())?;
    let scip = config.raw.scip.clone().unwrap_or_default();
    if scip.mode == ScipMode::Off {
        ensure!(!explicit, "scip.mode is off");
        return Ok(prepared);
    }

    let frontends: Vec<_> = facade.frontends().iter().map(|f| f.as_ref()).collect();
    let discovery = discover_files(root, &config, &frontends)?;
    config.nested = discovery.nested;
    let required = scip.mode == ScipMode::Required;
    if !explicit && !required && !config.turns_on("no_unused_code") {
        return Ok(prepared);
    }
    let files = &discovery.files;
    if generate {
        match prepared.generate(options, cache, files, explicit) {
            Ok(()) => {}
            Err(error) if explicit || required => return Err(error),
            Err(error) => prepared
                .notes
                .push(format!("cannot refresh SCIP indexes: {error:#}")),
        }
    }
    prepared.finish(options, &config, files, explicit)?;
    Ok(prepared)
}

impl Prepared {
    fn finish(
        &mut self,
        options: &mut CheckOptions,
        config: &LoadedConfig,
        files: &[SourceFile],
        explicit: bool,
    ) -> Result<()> {
        let standard = options.project_root.join("index.scip");
        let scip = config.raw.scip.clone().unwrap_or_default();
        let required = scip.mode == ScipMode::Required;
        if explicit || (required && !self.notes.is_empty()) {
            self.validate(options, config, files, required)?;
        } else if options.scip_indexes.is_empty() && scip.indexes.is_empty() && standard.is_file() {
            let paths = std::slice::from_ref(&standard);
            match ScipCoverage::read(paths, &options.project_root, files) {
                Ok(_) => options.scip_indexes.push(standard),
                Err(err) if required => return Err(err.into()),
                Err(err) => self.notes.push(format!("ignoring index.scip: {err}")),
            }
        }
        Ok(())
    }

    fn generate(
        &mut self,
        options: &mut CheckOptions,
        cache: Option<Cache>,
        files: &[SourceFile],
        explicit: bool,
    ) -> Result<()> {
        ensure!(
            env::var_os("ARCHMONITOR_INDEXING").is_none(),
            "already running an indexer"
        );
        let root = &options.project_root;
        let cache = cache.context("set XDG_CACHE_HOME to a directory outside the checkout")?;
        self.lock = Some(cache.lock(root)?);
        let plan = Plan::new(root, files);
        let inputs = fingerprint(files, &plan)?;
        let build = Build {
            cache: &cache,
            root,
            files,
            inputs: &inputs,
            explicit,
        };
        for language in &plan.unsupported {
            self.notes
                .push(format!("no supported build found for {language}"));
        }
        for (job, sources) in &plan.jobs {
            let name = job.tool.name();
            let directory = job.directory.display();
            match build.index(job, sources) {
                Ok(Some(path)) => options.scip_indexes.push(path),
                Ok(None) => self.notes.push(format!(
                    "run `archmonitor index` to enable {name} in {directory}"
                )),
                Err(error) => self.notes.push(format!("{name} in {directory}: {error:#}")),
            }
        }
        Ok(())
    }

    fn validate(
        &mut self,
        options: &CheckOptions,
        config: &LoadedConfig,
        files: &[SourceFile],
        required: bool,
    ) -> Result<()> {
        let mut paths = options.scip_indexes.clone();
        if required {
            paths.extend(
                config
                    .raw
                    .scip
                    .iter()
                    .flat_map(|s| &s.indexes)
                    .map(|name| options.project_root.join(name)),
            );
        }
        let coverage = ScipCoverage::read(&paths, &options.project_root, files)?;
        let covered = coverage.covered.len();
        if covered == 0 || covered < files.len() {
            let message = format!("SCIP indexes cover {covered} of {} files", files.len());
            if required {
                bail!("{message}. {}", self.notes.join("\n"));
            }
            self.notes.push(message);
        }
        Ok(())
    }
}
