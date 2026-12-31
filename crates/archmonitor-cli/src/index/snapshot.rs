//! A portable record of a successful build. The checkout's receipt is the
//! only authority to refresh it. Exported snapshots contain no such receipt.
use super::cache::{digest, Cache};
use super::plan::Plan;
use crate::old_version::OldVersion;
use crate::temporary::TemporaryDirectory;
use anyhow::{ensure, Context, Result};
use archmonitor_core::ScipCoverage;
use archmonitor_plugin_api::{slash_path, SourceFile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const MANIFEST: &str = "snapshot.json";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct IndexSnapshot {
    version: u32,
    inputs: String,
    profile: String,
    jobs: BTreeMap<String, String>,
    covered: BTreeSet<PathBuf>,
    roots: BTreeMap<String, PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Generations {
    current: Option<IndexSnapshot>,
    previous: Option<IndexSnapshot>,
}

fn job_key(root: &Path, job: &super::plan::Job) -> Result<String> {
    Ok(format!(
        "{} {} {}",
        job.tool.name(),
        job.tool.version(),
        slash_path(job.directory.strip_prefix(root)?)
    ))
}

fn inputs(
    root: &Path,
    files: &[SourceFile],
    plan: &Plan,
    base: Option<&OldVersion>,
) -> Result<String> {
    let mut hash = Sha256::new();
    let mut add = |path: &Path, bytes: &[u8]| {
        let name = slash_path(path);
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    let mut sources: Vec<_> = files.iter().collect();
    sources.sort_by_key(|file| &file.relative_path);
    for file in sources {
        add(&file.relative_path, file.contents.as_bytes());
    }
    for path in &plan.inputs {
        let relative = path.strip_prefix(root)?;
        if let Some(text) = base.and_then(|b| b.original_setting(path)) {
            add(relative, text.as_bytes());
        } else {
            add(relative, &fs::read(path)?);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "invalid file {}",
        path.display()
    );
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn paths(dir: &Path, snapshot: &IndexSnapshot) -> Result<Vec<(PathBuf, Option<PathBuf>)>> {
    ensure!(
        snapshot.version == VERSION && !snapshot.jobs.is_empty(),
        "invalid SCIP snapshot version or jobs"
    );
    snapshot
        .jobs
        .iter()
        .map(|(key, hash)| {
            let root = snapshot.roots.get(key).cloned();
            if let Some(dir) = &root {
                ensure!(
                    dir.components()
                        .all(|p| matches!(p, std::path::Component::Normal(_))),
                    "invalid SCIP project root"
                );
            }
            ensure!(
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid SCIP digest"
            );
            let file = dir.join(format!("{hash}.scip"));
            ensure!(
                fs::symlink_metadata(&file)?.is_file() && digest(&file)? == *hash,
                "damaged SCIP snapshot file {}",
                file.display()
            );
            Ok((file, root))
        })
        .collect()
}

impl Cache {
    fn history(&self) -> Result<Generations> {
        read(&self.project.join("history.json"))
    }

    pub(super) fn remember(
        &self,
        root: &Path,
        files: &[SourceFile],
        indexes: &[PathBuf],
    ) -> Result<bool> {
        let plan = Plan::new(root, files);
        if indexes.is_empty() || indexes.len() != plan.jobs.len() {
            return Ok(false);
        }
        let (coverage, directories) = ScipCoverage::with_roots(indexes, root, files)?;
        if coverage.covered.len() != files.len() {
            return Ok(false);
        }
        let mut roots = BTreeMap::new();
        ensure!(coverage.stale.is_empty(), "cannot keep stale SCIP snapshot");
        let temp = TemporaryDirectory::create_in(&self.project)?;
        let mut jobs = BTreeMap::new();
        for ((job, path), directory) in plan.jobs.keys().zip(indexes).zip(directories) {
            let key = job_key(root, job)?;
            if let Some(directory) = directory {
                roots.insert(key.clone(), directory);
            }
            let hash = digest(path)?;
            let name = format!("{hash}.scip");
            let staged = temp.path().join(&name);
            fs::copy(path, &staged)?;
            ensure!(digest(&staged)? == hash, "SCIP file changed while copying");
            fs::rename(staged, self.project.join(name))?;
            jobs.insert(key, hash);
        }
        let next = IndexSnapshot {
            version: VERSION,
            inputs: inputs(root, files, &plan, None)?,
            jobs,
            profile: super::cache::build_profile(),
            covered: coverage.covered,
            roots,
        };
        self.publish(next, &temp)?;
        Ok(true)
    }

    fn publish(&self, next: IndexSnapshot, temp: &TemporaryDirectory) -> Result<()> {
        let mut history = self.history().unwrap_or_default();
        if history
            .current
            .as_ref()
            .is_none_or(|old| old.inputs != next.inputs)
        {
            history.previous = history.current.take();
        }
        history.current = Some(next);
        let stage = temp.path().join("history.json");
        fs::write(&stage, serde_json::to_vec(&history)?)?;
        fs::rename(stage, self.project.join("history.json"))?;
        self.retire(&history);
        Ok(())
    }

    fn retire(&self, history: &Generations) {
        let snapshots = history.current.iter().chain(&history.previous);
        let keep: BTreeSet<_> = snapshots.flat_map(|s| s.jobs.values()).collect();
        let entries = fs::read_dir(&self.project).into_iter().flatten().flatten();
        for path in entries.map(|entry| entry.path()) {
            let Some(name) = path.file_name().and_then(|p| p.to_str()) else {
                continue;
            };
            let Some(key) = name.strip_suffix(".scip") else {
                continue;
            };
            if key.len() == 64
                && key.bytes().all(|b| b.is_ascii_hexdigit())
                && !keep.contains(&key.to_owned())
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub(super) fn export(&self, destination: &Path, managed: &[PathBuf]) -> Result<()> {
        let snapshot = self
            .history()?
            .current
            .context("no successful SCIP snapshot")?;
        let hashes = managed
            .iter()
            .map(|p| digest(p))
            .collect::<Result<BTreeSet<_>>>()?;
        ensure!(
            hashes == snapshot.jobs.values().cloned().collect(),
            "SCIP build incomplete"
        );
        ensure!(
            !destination.try_exists()?,
            "SCIP export already exists: {}",
            destination.display()
        );
        let parent = destination.parent().context("invalid SCIP export path")?;
        fs::create_dir_all(parent)?;
        let temp = TemporaryDirectory::create_in(parent)?;
        for (file, _) in paths(&self.project, &snapshot)? {
            fs::copy(&file, temp.path().join(file.file_name().unwrap()))?;
        }
        fs::write(temp.path().join(MANIFEST), serde_json::to_vec(&snapshot)?)?;
        fs::rename(temp.path(), destination)?;
        Ok(())
    }
}

use archmonitor_core::{discover_files, load_config, CheckFacade, CheckOptions, ComparisonIndexes};

fn sources(facade: &CheckFacade, root: &Path, path: Option<&Path>) -> Result<Vec<SourceFile>> {
    let frontends: Vec<_> = facade.frontends().iter().map(|f| f.as_ref()).collect();
    let config = load_config(root, path)?;
    ensure!(
        config
            .raw
            .scip
            .as_ref()
            .is_none_or(|s| s.indexes.is_empty() && s.mode != archmonitor_core::ScipMode::Off),
        "managed comparisons require SCIP enabled without named indexes"
    );
    Ok(discover_files(root, &config, &frontends)?.files)
}

impl IndexSnapshot {
    fn check_selection(&self, options: &CheckOptions) -> Result<()> {
        let hashes = options
            .scip_indexes
            .iter()
            .map(|p| digest(p))
            .collect::<Result<BTreeSet<_>>>()?;
        ensure!(
            hashes == self.jobs.values().cloned().collect(),
            "current indexes differ from managed build"
        );
        Ok(())
    }
    fn verify(&self, root: &Path, files: &[SourceFile], base: Option<&OldVersion>) -> Result<()> {
        let plan = Plan::new(root, files);
        let expected = plan
            .jobs
            .keys()
            .map(|job| job_key(root, job))
            .collect::<Result<BTreeSet<_>>>()?;
        ensure!(
            self.jobs.keys().eq(expected.iter())
                && self.roots.keys().all(|key| expected.contains(key)),
            "unexpected SCIP build in snapshot"
        );
        ensure!(
            self.inputs == inputs(root, files, &plan, base)?,
            "SCIP snapshot inputs do not match {}",
            root.display()
        );
        ensure!(
            self.covered.len() == files.len()
                && files
                    .iter()
                    .all(|f| self.covered.contains(&f.relative_path)),
            "incomplete SCIP snapshot coverage"
        );
        Ok(())
    }
}

impl super::Prepared {
    pub(crate) fn comparison(
        &mut self,
        facade: CheckFacade,
        options: &CheckOptions,
        base: &OldVersion,
        dir: Option<&Path>,
    ) -> Result<CheckFacade> {
        if dir.is_none() && (!self.managed || self.lock.is_none()) {
            return Ok(facade);
        }
        match self.load_pair(&facade, options, base, dir) {
            Ok(pair) => {
                self.notes
                    .push("SCIP comparison uses separate snapshots".into());
                if pair.has_gaps() {
                    self.notes.push(
                        "SCIP comparison uses source for unmatched or overlapping builds".into(),
                    );
                }
                Ok(facade.with_comparison_indexes(pair))
            }
            Err(e) if dir.is_some() => Err(e.context("cannot use --base-scip")),
            Err(e) => {
                self.notes.push(format!(
                    "no matching SCIP snapshots ({e:#}), using shared evidence where possible"
                ));
                Ok(facade)
            }
        }
    }

    fn load_pair(
        &self,
        facade: &CheckFacade,
        options: &CheckOptions,
        base: &OldVersion,
        dir: Option<&Path>,
    ) -> Result<ComparisonIndexes> {
        ensure!(
            self.managed && self.lock.is_some(),
            "run archmonitor index in the current checkout first"
        );
        let root = &options.project_root;
        let cache = Cache::for_root(root).context("missing cache")?;
        let history = cache.history()?;
        let now = history.current.context("no current snapshot")?;
        let current = sources(facade, root, options.config_path.as_deref())?;
        now.verify(root, &current, None)?;
        now.check_selection(options)?;
        let before = &base.project_root()?;
        let old = sources(facade, before, base.config_path().as_deref())?;
        let (old_paths, old_jobs) = base_paths(
            &cache.project,
            &now,
            history.previous,
            dir,
            before,
            &old,
            base,
        )?;
        let new_paths = paths(&cache.project, &now)?;
        let new_jobs: Vec<_> = now.jobs.keys().cloned().collect();
        ComparisonIndexes::read_jobs(
            (before, &old, &old_paths),
            (root, &current, &new_paths),
            [&old_jobs, &new_jobs],
        )?
        .context("SCIP producer or file coverage mismatch")
    }
}

type NamedJobs = (Vec<(PathBuf, Option<PathBuf>)>, Vec<String>);

fn base_paths(
    cache: &Path,
    now: &IndexSnapshot,
    previous: Option<IndexSnapshot>,
    dir: Option<&Path>,
    before: &Path,
    old: &[SourceFile],
    base: &OldVersion,
) -> Result<NamedJobs> {
    let borrowed;
    let (folder, then) = if let Some(folder) = dir {
        borrowed = read(&folder.join(MANIFEST))?;
        (folder, &borrowed)
    } else if now.inputs == inputs(before, old, &Plan::new(before, old), Some(base))? {
        (cache, now)
    } else {
        (cache, previous.as_ref().context("no previous generation")?)
    };
    then.verify(before, old, Some(base))?;
    ensure!(then.profile == now.profile, "different SCIP builds");
    Ok((paths(folder, then)?, then.jobs.keys().cloned().collect()))
}
