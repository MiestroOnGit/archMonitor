use super::{
    BoundScip, CheckOptions, Code, FacadeError, LoadedConfig, Rc, Scip, ScipMode, ScipNeeds,
    SourceFile,
};
use crate::scip::{ScipCoverage, ScipError};
use archmonitor_plugin_api::slash_path;
use std::path::PathBuf;

pub(super) fn load(
    config: &LoadedConfig,
    code: &Code,
    options: &CheckOptions,
    needs: ScipNeeds,
    notes: &mut Vec<String>,
) -> Result<Rc<Scip>, FacadeError> {
    let mode = config.raw.scip.as_ref().map(|s| s.mode).unwrap_or_default();
    let (mut paths, missing) = indexes(config, code, options, mode);
    if !needs.graph && !needs.usage && !needs.tests && !needs.required {
        if !paths.is_empty() && !config.turns_on("weakened_tests") {
            notes.push("no enabled rule reads SCIP indexes".into());
        }
        return Ok(Rc::default());
    }
    if let Some(index) = missing.first().filter(|_| needs.required) {
        return Err(FacadeError::Message(format!(
            "required SCIP index {index} does not exist"
        )));
    }
    notes.extend(
        missing.iter().map(|index| {
            format!("the SCIP index {index} does not exist, using source where needed")
        }),
    );
    if paths.is_empty() {
        return Ok(Rc::default());
    }
    let cache = code.compared_with.map(|(_, cache)| cache);
    if let Some(saved) = cache.and_then(|cache| cache.borrow().get(&paths).cloned()) {
        return Ok(saved);
    }
    let index = Rc::new(read_indexes(&mut paths, options, needs.required, notes)?);
    if let Some(cache) = cache {
        cache.borrow_mut().insert(paths, index.clone());
    }
    Ok(index)
}

pub(super) fn describe(bound: &BoundScip<'_>, code: &Code, notes: &mut Vec<String>) {
    if bound.indexed() == 0 && !bound.scip.roots.is_empty() && code.compared_with.is_none() {
        notes.push("the SCIP indexes are about no file of this project".into());
    }
    if let Some(first) = bound.stale.first() {
        notes.push(format!(
            "the SCIP indexes do not fit {} of {} files, such as {}; write them again after a change",
            bound.stale.len(),
            bound.indexed(),
            slash_path(first)
        ));
    }
}

/// As with a missing build artifact, ignore a damaged optional index. Always
/// report errors for files the caller explicitly supplied on the command line.
fn read_indexes(
    paths: &mut Vec<PathBuf>,
    options: &CheckOptions,
    required: bool,
    notes: &mut Vec<String>,
) -> Result<Scip, ScipError> {
    loop {
        let error = match Scip::read(paths) {
            Ok(scip) => return Ok(scip),
            Err(error) => error,
        };
        let path = match &error {
            ScipError::Read { path, .. }
            | ScipError::Format { path }
            | ScipError::SnapshotRoot { path } => path,
        };
        if required || options.scip_indexes.contains(path) {
            return Err(error);
        }
        notes.push(format!("ignoring optional SCIP index: {error}"));
        paths.retain(|p| p != path);
    }
}

/// In a comparison, validate the index against the checkout that produced it.
/// Only unchanged files can then use its symbols on both sides.
pub(super) fn require_coverage(
    code: &Code,
    bound: &BoundScip<'_>,
    files: &[SourceFile],
) -> Result<(), FacadeError> {
    let coverage = match code.compared_with {
        Some(_) => ScipCoverage::of(bound.scip, code.named_root, files),
        None => bound.coverage(),
    };
    if let Some(first) = coverage.stale.first() {
        return Err(FacadeError::Message(format!(
            "required SCIP index is stale for {}",
            slash_path(first)
        )));
    }
    if coverage.covered.is_empty() {
        return Err(FacadeError::Message(
            "required SCIP indexes cover no source files. Run `archmonitor index` or supply --scip"
                .into(),
        ));
    }
    if let Some(file) = files
        .iter()
        .find(|f| !coverage.covered.contains(&f.relative_path))
    {
        return Err(FacadeError::Message(format!(
            "required SCIP indexes cover {} of {} files, missing {}",
            coverage.covered.len(),
            files.len(),
            slash_path(&file.relative_path)
        )));
    }
    Ok(())
}

/// The indexes to read, and those that the config names and that are not there.
fn indexes(
    config: &LoadedConfig,
    code: &Code,
    options: &CheckOptions,
    mode: ScipMode,
) -> (Vec<PathBuf>, Vec<String>) {
    if mode == ScipMode::Off {
        return (Vec::new(), Vec::new());
    }
    let config = config.raw.scip.as_ref();
    let named = config.map(|scip| scip.indexes.as_slice());
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for index in named.unwrap_or_default() {
        // A build writes them beside the current code, also for a check of an older version.
        let path = code.named_root.join(index);
        if path.is_file() {
            found.push(path);
        } else {
            missing.push(index.clone());
        }
    }
    found.extend(options.scip_indexes.iter().cloned());
    (found, missing)
}
