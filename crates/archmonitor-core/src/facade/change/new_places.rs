//! The old code where the change puts it. A file that moves gets other settings, and what
//! it had before under those is not new.

use super::{Base, Comparison, IndexCache, Purpose};
use crate::baseline::Baseline;
use crate::facade::code::Code;
use crate::facade::{CheckFacade, CheckOptions, Checked, FacadeError};
use crate::report::Finding;
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

impl CheckFacade {
    /// Let the old code have what it has by the settings of the new places, too.
    pub(super) fn add_old_code_at_new_places(
        &self,
        rules: &mut Comparison,
        options: &CheckOptions,
        base: &Base,
        indexes: &IndexCache,
    ) -> Result<(), FacadeError> {
        if !base.renames.is_empty() {
            let moved = self.old_code_at_new_places(&rules.after, options, base, indexes)?;
            rules.before.add_missing(moved);
        }
        Ok(())
    }

    /// Check the old contents of the files that `after` covers, with the same settings.
    fn old_code_at_new_places(
        &self,
        after: &Checked,
        options: &CheckOptions,
        base: &Base,
        indexes: &IndexCache,
    ) -> Result<Checked, FacadeError> {
        let root = &options.project_root;
        let renames = base.renames.iter();
        let origins: HashMap<&Path, &Path> = renames
            .map(|(old, new)| (new.as_path(), old.as_path()))
            .collect();
        let files = after.graph.files.iter().filter_map(|file| {
            let origin = origins.get(file.path.as_path()).copied();
            let path = base.project_root.join(origin.unwrap_or(&file.path));
            // A file that is not there is new.
            let contents = fs::read(path).ok()?;
            Some(SourceFile {
                path: root.join(&file.path),
                relative_path: file.path.clone(),
                language: file.language.clone(),
                contents: String::from_utf8_lossy(&contents).into_owned(),
            })
        });
        let code = Code {
            is_changed: true,
            ..Code::compared(options, root, indexes)
        };
        let pipeline = self.pipeline(
            &code,
            options,
            after.config.clone(),
            files.collect(),
            Purpose::Check,
            None,
        )?;
        Ok(self.judge(pipeline, None))
    }
}

impl Checked {
    /// Take over the findings and comments of the same code that are not here.
    pub(super) fn add_missing(&mut self, other: Self) {
        self.add_missing_findings(other.report.findings.iter());

        let accepted = self.accepted.iter().map(|(finding, _)| finding.clone());
        let known = Baseline::from_findings(&accepted.collect::<Vec<Finding>>());
        let missing = known.missing(other.accepted.iter().map(|(finding, _)| finding));
        let missing = missing.into_iter().filter_map(|finding| {
            let mut accepted = other.accepted.iter();
            accepted.find(|(it, _)| std::ptr::eq(it, finding)).cloned()
        });
        self.accepted.extend(missing);

        let files = self.comments.iter().map(|comment| comment.file.clone());
        let files: BTreeSet<_> = files.collect();
        let missing = other.comments.into_iter();
        self.comments
            .extend(missing.filter(|comment| !files.contains(&comment.file)));
    }

    pub(super) fn add_missing_findings<'a>(&mut self, more: impl Iterator<Item = &'a Finding>) {
        let known = Baseline::from_findings(&self.report.findings);
        let missing = known.missing(more).into_iter().cloned();
        self.report.findings.extend(missing);
    }
}
