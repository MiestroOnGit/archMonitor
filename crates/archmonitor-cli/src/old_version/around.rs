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
    /// What this one covers of the project inside.
    before: Parts,
    /// The same after the change, which can have dropped a part.
    now: Parts,
}

/// The parts of a project that another one covers, by its source roots.
enum Parts {
    All,
    Some(Vec<PathBuf>),
}

impl Parts {
    fn contain(&self, file: &Path) -> bool {
        match self {
            Self::All => true,
            Self::Some(parts) => parts.iter().any(|part| file.starts_with(part)),
        }
    }
}

impl OldVersion {
    pub fn project_around(&self, options: &CheckOptions) -> Result<Option<Around>> {
        let root = self.project_root()?;
        let above = match find_project_root(&root) {
            Ok((above, _)) if options.config_path.is_none() && above != root => above,
            _ => return Ok(None),
        };
        let inside = root.strip_prefix(&above).unwrap_or(&root).to_path_buf();
        let levels = inside.components().count();
        let Some(now) = options.project_root.ancestors().nth(levels) else {
            return Ok(None);
        };
        let before = covered_parts(&above, now, &inside)?;
        if matches!(&before, Parts::Some(parts) if parts.is_empty()) {
            return Ok(None);
        }
        // The change can have moved the config.
        if !find_project_root(now).is_ok_and(|(found, _)| found == now) {
            return Ok(None);
        }
        Ok(Some(Around {
            options: CheckOptions {
                project_root: now.to_path_buf(),
                ..options.clone()
            },
            now: covered_parts(now, now, &inside)?,
            inside,
            before,
        }))
    }
}

impl Around {
    pub fn covers_all(&self) -> bool {
        matches!((&self.before, &self.now), (Parts::All, Parts::All))
    }

    /// Add what the project inside finds in files that this one does not cover. Where the
    /// change drops a part, both can find the same.
    pub fn add_uncovered(&self, report: &mut CheckReport, own: CheckReport) {
        for (list, own) in [
            (&mut report.findings, own.findings),
            (&mut report.allowed, own.allowed),
        ] {
            let own = own.into_iter().map(|finding| self.seen_from_here(finding));
            let own = own.filter(|finding| !self.is_covered(finding));
            let new: Vec<Finding> = own
                .filter(|finding| !list.iter().any(|other| is_same(finding, other)))
                .collect();
            list.extend(new);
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
        let file = finding.file.as_ref();
        file.is_some_and(|file| self.before.contain(file) && self.now.contain(file))
    }
}

/// Whether both are about the same place. The limits can be others.
fn is_same(left: &Finding, right: &Finding) -> bool {
    left.rule_id == right.rule_id
        && (&left.file, left.line) == (&right.file, right.line)
        && (&left.package, &left.type_name) == (&right.package, &right.type_name)
        && left.value.is_some() == right.value.is_some()
        && (left.value.is_some() || left.message == right.message)
}

/// Which parts of `inside` the project at `above` covers. Its config names it as
/// `named_above` where it writes full paths.
fn covered_parts(above: &Path, named_above: &Path, inside: &Path) -> Result<Parts> {
    let mut config = load_config(above, None)?;
    config.make_roots_relative(named_above);
    if config.excludes(inside)? {
        return Ok(Parts::Some(Vec::new()));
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
        return Ok(Parts::All);
    }
    let parts = roots.into_iter().filter(|root| root.starts_with(inside));
    Ok(Parts::Some(parts.collect()))
}
