//! The project that held this one before the change gave it a config of its own.

use super::OldVersion;
use anyhow::Result;
use archmonitor_core::{find_project_root, load_config, CheckOptions, CheckReport, Finding};
use archmonitor_plugin_api::slash_path;
use std::path::{Path, PathBuf};

/// The old rules for the code are those of this project, so the check has to start
/// there.
pub struct Around {
    pub options: CheckOptions,
    /// The project inside, relative to this one.
    inside: PathBuf,
    /// The source roots of this one that are parts of the project inside. None if it
    /// covers all of that.
    parts: Vec<PathBuf>,
}

impl OldVersion {
    pub fn project_around(&self, options: &CheckOptions) -> Result<Option<Around>> {
        let root = self.project_root()?;
        let above = match find_project_root(&root) {
            Ok((above, _)) if options.config_path.is_none() && above != root => above,
            _ => return Ok(None),
        };
        let inside = root.strip_prefix(&above).unwrap_or(&root).to_path_buf();
        let Some(parts) = covered_parts(&above, &inside)? else {
            return Ok(None);
        };
        let levels = inside.components().count();
        let Some(now) = options.project_root.ancestors().nth(levels) else {
            return Ok(None);
        };
        // The change can have moved the config.
        let has_config = find_project_root(now).is_ok_and(|(found, _)| found == now);
        Ok(has_config.then(|| Around {
            options: CheckOptions {
                project_root: now.to_path_buf(),
                ..options.clone()
            },
            inside,
            parts,
        }))
    }
}

impl Around {
    pub fn covers_all(&self) -> bool {
        self.parts.is_empty()
    }

    /// Add what the project inside finds in files that this one does not cover.
    pub fn add_uncovered(&self, report: &mut CheckReport, own: CheckReport) {
        for (list, own) in [
            (&mut report.findings, own.findings),
            (&mut report.allowed, own.allowed),
        ] {
            let own = own.into_iter().map(|finding| self.seen_from_here(finding));
            list.extend(own.filter(|finding| !self.is_covered(finding)));
        }
    }

    /// The finding with its paths relative to this project.
    fn seen_from_here(&self, mut finding: Finding) -> Finding {
        let files = finding.related.iter_mut().map(|related| &mut related.file);
        for file in files.chain(&mut finding.file) {
            // Windows would join them by a backslash.
            *file = PathBuf::from(slash_path(&self.inside.join(&*file)));
        }
        finding
    }

    fn is_covered(&self, finding: &Finding) -> bool {
        let is_in_part = |file: &PathBuf| self.parts.iter().any(|part| file.starts_with(part));
        finding.file.as_ref().is_some_and(is_in_part)
    }
}

/// Which parts of `inside` the project at `above` covers: none for `None`, and all for
/// an empty list.
fn covered_parts(above: &Path, inside: &Path) -> Result<Option<Vec<PathBuf>>> {
    let config = load_config(above, None)?;
    if config.excludes(inside)? {
        return Ok(None);
    }
    let roots = config.raw.roots.iter();
    let roots: Vec<PathBuf> = roots
        .map(|root| Path::new(root).components().collect::<PathBuf>())
        .map(|root| {
            root.strip_prefix(".")
                .map(Path::to_path_buf)
                .unwrap_or(root)
        })
        .collect();
    if roots.is_empty() || roots.iter().any(|root| inside.starts_with(root)) {
        return Ok(Some(Vec::new()));
    }
    let parts = roots.into_iter().filter(|root| root.starts_with(inside));
    let parts: Vec<PathBuf> = parts.collect();
    Ok((!parts.is_empty()).then_some(parts))
}
