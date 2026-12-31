//! Prepare indexes once on the current checkout. Only checks can refresh a
//! managed build. Graph queries may read its last matching index.

mod cache;
mod plan;
mod process;
mod release;
mod snapshot;
mod tools;

use crate::registry;
use anyhow::{bail, ensure, Context, Result};
use archmonitor_core::{
    discover_files, load_config, CheckFacade, CheckOptions, FacadeError, ScipConfig, ScipCoverage,
    ScipMode,
};
use archmonitor_plugin_api::SourceFile;
use cache::{fingerprint, Build, Cache, Index};
use plan::Plan;
use std::env;
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Build,
    Refresh,
    Compare { prior_demand: bool },
    ReadOnly,
}

#[derive(Default)]
pub(crate) struct Prepared {
    pub notes: Vec<String>,
    // A second check may replace the indexes once this one has read them.
    lock: Option<File>,
    managed: bool,
    recorded: bool,
}

pub(crate) fn run(mut options: CheckOptions, export: Option<PathBuf>) -> Result<u8> {
    let facade = CheckFacade::new(registry::frontends());
    let prepared = prepare(&mut options, &facade, Action::Build)?;
    for note in prepared.notes {
        eprintln!("note {note}");
    }
    ensure!(
        !options.scip_indexes.is_empty(),
        "no SCIP index was generated"
    );
    if let Some(dir) = export {
        ensure!(prepared.recorded, "cannot export incomplete SCIP build");
        let cache = Cache::for_root(&options.project_root).context("no cache directory")?;
        cache.export(&env::current_dir()?.join(dir), &options.scip_indexes)?;
    }
    for path in options.scip_indexes {
        println!("Wrote {}", path.display());
    }
    Ok(0)
}

/// Keep the cache locked while the graph is extracted. Notes must stay out of
/// the graph and the answer to a dependency question.
pub(crate) fn query<T>(
    mut options: CheckOptions,
    ask: impl FnOnce(&CheckFacade, &CheckOptions) -> Result<T, FacadeError>,
) -> Result<T> {
    let facade = CheckFacade::new(registry::frontends()).with_note_handler(|note| {
        eprintln!("note {note}");
    });
    let prepared = prepare(&mut options, &facade, Action::ReadOnly)?;
    for note in prepared.notes {
        eprintln!("note {note}");
    }
    Ok(ask(&facade, &options)?)
}

pub(crate) fn prepare(
    options: &mut CheckOptions,
    facade: &CheckFacade,
    action: Action,
) -> Result<Prepared> {
    let explicit = action == Action::Build;
    let mut prepared = Prepared::default();
    let root = &options.project_root;
    let cache = Cache::for_root(root).filter(|c| explicit || c.project.is_dir());
    if !explicit && cache.is_none() && !root.join("index.scip").is_file() {
        return Ok(prepared);
    }
    if load_config(root, options.config_path.as_deref())?
        .raw
        .scip
        .is_some_and(|s| s.mode == ScipMode::Off)
    {
        ensure!(!explicit, "scip.mode is off");
        return Ok(prepared);
    }
    let mut cache = cache;
    // A waiting check needs the files as they are after acquiring the lock.
    if let Some(dir) = &cache {
        match lock(dir, root, action) {
            Ok(lock) => prepared.lock = Some(lock),
            Err(error) if explicit => return Err(error),
            Err(error) => {
                cache = None;
                prepared
                    .notes
                    .push(format!("cannot lock SCIP indexes: {error:#}"));
            }
        }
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
    if facade.requires_links() || wants_indexes(action, &config) {
        prepared.select(options, facade, cache, &discovery.files, action, &scip)?;
    }
    Ok(prepared)
}

fn wants_indexes(action: Action, config: &archmonitor_core::LoadedConfig) -> bool {
    let needs = config.scip_needs();
    matches!(action, Action::Build | Action::ReadOnly)
        || needs.required
        || needs.graph
        || needs.usage
        || matches!(action, Action::Compare { prior_demand } if prior_demand || config.turns_on("weakened_tests"))
}

pub(crate) fn comparison_action(facade: &CheckFacade, base: &archmonitor_core::Base) -> Action {
    let check = Action::Compare {
        prior_demand: false,
    };
    let root = &base.project_root;
    let Ok(mut config) = load_config(root, base.config_path.as_deref()) else {
        // check_change handles missing and invalid policy files.
        return check;
    };
    let frontends: Vec<_> = facade.frontends().iter().map(|f| f.as_ref()).collect();
    // The old policy can refer to a moved root. The comparison itself
    // follows renames, while this preliminary scan only decides demand.
    if let Ok(discovery) = discover_files(root, &config, &frontends) {
        config.nested = discovery.nested;
    }
    Action::Compare {
        prior_demand: wants_indexes(check, &config),
    }
}

fn lock(cache: &Cache, root: &Path, action: Action) -> Result<File> {
    ensure!(
        env::var_os("ARCHMONITOR_INDEXING").is_none(),
        "already running an indexer"
    );
    cache.lock(root, action == Action::ReadOnly)
}

impl Prepared {
    fn select(
        &mut self,
        options: &mut CheckOptions,
        facade: &CheckFacade,
        cache: Option<Cache>,
        files: &[SourceFile],
        action: Action,
        scip: &ScipConfig,
    ) -> Result<()> {
        let explicit = action == Action::Build;
        let required = scip.mode == ScipMode::Required;
        let indexes = self.available(options, facade, cache.as_ref(), files, action)?;
        self.managed = !indexes.is_empty();
        if !explicit && indexes.is_empty() {
            self.standard_index(options, files, scip)?;
        }
        let changed = indexes.iter().any(|i| i.pending.is_some());
        if explicit || (required && (changed || !self.notes.is_empty())) {
            self.validate(options, scip, files, &indexes)?;
        }
        let published = indexes
            .into_iter()
            .map(Index::publish)
            .collect::<Result<Vec<_>>>()?;
        if let Some(cache) = cache.filter(|_| changed) {
            self.recorded = cache.remember(&options.project_root, files, &published)?;
        }
        options.scip_indexes.extend(published);
        Ok(())
    }

    fn available(
        &mut self,
        options: &CheckOptions,
        facade: &CheckFacade,
        cache: Option<&Cache>,
        files: &[SourceFile],
        action: Action,
    ) -> Result<Vec<Index>> {
        let explicit = action == Action::Build;
        let indexes = match cache {
            Some(cache) => match self.managed_indexes(options, facade, cache, files, action) {
                Ok(indexes) => indexes,
                Err(error) if explicit => return Err(error),
                Err(error) => {
                    self.notes
                        .push(format!("cannot use managed SCIP indexes: {error:#}"));
                    Vec::new()
                }
            },
            None if explicit => bail!("set XDG_CACHE_HOME to a directory outside the checkout"),
            None => Vec::new(),
        };
        Ok(indexes)
    }

    fn standard_index(
        &mut self,
        options: &mut CheckOptions,
        files: &[SourceFile],
        scip: &ScipConfig,
    ) -> Result<()> {
        if !options.scip_indexes.is_empty() || !scip.indexes.is_empty() {
            return Ok(());
        }
        let required = scip.mode == ScipMode::Required;
        let standard = options.project_root.join("index.scip");
        if standard.is_file() {
            let paths = std::slice::from_ref(&standard);
            match ScipCoverage::read(paths, &options.project_root, files) {
                Ok(_) => options.scip_indexes.push(standard),
                Err(err) if required => return Err(err.into()),
                Err(err) => self.notes.push(format!("ignoring index.scip: {err}")),
            }
        }
        Ok(())
    }

    fn managed_indexes(
        &mut self,
        options: &CheckOptions,
        facade: &CheckFacade,
        cache: &Cache,
        files: &[SourceFile],
        action: Action,
    ) -> Result<Vec<Index>> {
        let root = &options.project_root;
        let mut indexes = Vec::new();
        let plan = Plan::new(root, files);
        let inputs = fingerprint(files, &plan)?;
        let build = Build {
            cache,
            root,
            files,
            inputs: &inputs,
            action,
        };
        for language in &plan.unsupported {
            self.notes
                .push(format!("no supported build found for {language}"));
        }
        for (job, sources) in &plan.jobs {
            let name = job.tool.name();
            let directory = job.directory.display();
            match build.index(job, sources) {
                Ok(Some(index)) => indexes.push(index),
                Ok(None) => self.notes.push(format!(
                    "run `archmonitor index` to enable {name} in {directory}"
                )),
                Err(error) => self.notes.push(format!("{name} in {directory}: {error:#}")),
            }
        }
        if indexes.iter().any(|i| i.pending.is_some()) {
            // An added file can shadow an import without editing any original input.
            let config = load_config(root, options.config_path.as_deref())?;
            let frontends: Vec<_> = facade.frontends().iter().map(|f| f.as_ref()).collect();
            let current = discover_files(root, &config, &frontends)?.files;
            ensure!(
                fingerprint(&current, &Plan::new(root, &current))? == inputs,
                "inputs changed while indexing. Run `archmonitor index` again"
            );
        }
        Ok(indexes)
    }

    fn validate(
        &mut self,
        options: &CheckOptions,
        config: &ScipConfig,
        files: &[SourceFile],
        indexes: &[Index],
    ) -> Result<()> {
        let mut paths: Vec<PathBuf> = indexes.iter().map(|i| i.path.clone()).collect();
        let required = config.mode == ScipMode::Required;
        if required {
            paths.extend(options.scip_indexes.iter().cloned());
            paths.extend(
                config
                    .indexes
                    .iter()
                    .map(|name| options.project_root.join(name)),
            );
        }
        let coverage = ScipCoverage::read(&paths, &options.project_root, files)?;
        let covered = coverage.covered.len();
        if covered == 0 || covered < files.len() {
            let message = format!("SCIP indexes cover {covered} of {} files", files.len());
            if required {
                self.notes.insert(0, message);
                bail!("{}", self.notes.join("\n"));
            }
            self.notes.push(message);
        }
        Ok(())
    }
}
