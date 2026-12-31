//! A portable record of a successful build. The checkout's receipt is the
//! only authority to refresh it. Exported snapshots contain no such receipt.
use super::cache::{digest, Cache, Index};
use super::plan::Plan;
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
}

#[derive(Default, Serialize, Deserialize)]
struct Generations {
    current: Option<IndexSnapshot>,
    previous: Option<IndexSnapshot>,
}

fn inputs(root: &Path, files: &[SourceFile], plan: &Plan) -> Result<String> {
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
        add(path.strip_prefix(root)?, &fs::read(path)?);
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

fn paths(dir: &Path, snapshot: &IndexSnapshot) -> Result<Vec<PathBuf>> {
    ensure!(
        snapshot.version == VERSION && !snapshot.jobs.is_empty(),
        "invalid SCIP snapshot version or jobs"
    );
    snapshot
        .jobs
        .values()
        .map(|hash| {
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
            Ok(file)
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
        indexes: &[Index],
    ) -> Result<()> {
        let plan = Plan::new(root, files);
        if indexes.is_empty() || indexes.len() != plan.jobs.len() {
            return Ok(());
        }
        let selected: Vec<_> = indexes.iter().map(|i| i.path.clone()).collect();
        let coverage = ScipCoverage::read(&selected, root, files)?;
        ensure!(coverage.stale.is_empty(), "cannot keep stale SCIP snapshot");
        let temp = TemporaryDirectory::create_in(&self.project)?;
        let mut jobs = BTreeMap::new();
        for (job, path) in plan.jobs.keys().zip(selected) {
            let key = format!(
                "{} {} {}",
                job.tool.name(),
                job.tool.version(),
                slash_path(job.directory.strip_prefix(root)?)
            );
            let hash = digest(&path)?;
            let name = format!("{hash}.scip");
            let staged = temp.path().join(&name);
            fs::copy(&path, &staged)?;
            ensure!(digest(&staged)? == hash, "SCIP file changed while copying");
            fs::rename(staged, self.project.join(name))?;
            jobs.insert(key, hash);
        }
        let next = IndexSnapshot {
            version: VERSION,
            inputs: inputs(root, files, &plan)?,
            jobs,
            profile: super::cache::build_profile(),
            covered: coverage.covered,
        };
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
        for file in paths(&self.project, &snapshot)? {
            fs::copy(&file, temp.path().join(file.file_name().unwrap()))?;
        }
        fs::write(temp.path().join(MANIFEST), serde_json::to_vec(&snapshot)?)?;
        fs::rename(temp.path(), destination)?;
        Ok(())
    }
}
