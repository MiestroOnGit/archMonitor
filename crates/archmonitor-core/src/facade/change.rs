//! Compare the code with a version of it from before a change.

mod merge;

use super::code::Code;
use super::moves::plain;
use super::{CheckFacade, CheckOptions, Checked, FacadeError};
use crate::baseline::Baseline;
use crate::config::{Growth, LoadedConfig, Response, Severity};
use crate::report::{Change, CheckReport, Finding};
use merge::{follow_rename, has_config, hidden_by_comments, is_same_finding};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The code from before a change.
#[derive(Clone, Debug)]
pub struct Base {
    /// The project root in a copy of the old version.
    pub project_root: PathBuf,
    /// The config of the old version. `None` looks for one in `project_root`.
    pub config_path: Option<PathBuf>,
    /// Files that the change renamed, from the old path to the new one. Both are
    /// relative to the project root.
    pub renames: HashMap<PathBuf, PathBuf>,
    /// Accept what the change hides with its config, its baseline, or new comments.
    pub allow_loosened: bool,
}

/// The code before and after a change, checked with the same config.
struct Comparison {
    before: Checked,
    after: Checked,
}

/// A baseline, and how far it lets a finding grow.
struct Accepted {
    baseline: Baseline,
    growth: Growth,
}

impl CheckFacade {
    /// Report what a change makes worse. The rules from before the change count
    /// as well as those after it, so loosening them hides nothing.
    pub fn check_change(
        &self,
        options: &CheckOptions,
        base: &Base,
    ) -> Result<CheckReport, FacadeError> {
        let mut base_options = CheckOptions {
            project_root: base.project_root.clone(),
            config_path: base.config_path.clone(),
            format: options.format,
        };
        let has_config = has_config(&base_options)?;
        if !has_config {
            base_options = options.clone();
        }
        let mut report = self.compare(options, &base_options, base)?;
        if !has_config {
            let note = "the base has no config, so the one of this change judged both versions";
            report.notes.push(note.into());
        }
        Ok(report)
    }

    fn compare(
        &self,
        options: &CheckOptions,
        base_options: &CheckOptions,
        base: &Base,
    ) -> Result<CheckReport, FacadeError> {
        let project = &options.project_root;
        let before = self.run_before(base_options, project, base, Vec::new())?;
        let after = self.run(&Code::current(options), options)?;
        let recorded = Accepted::beside(&before.config)?;
        let accepted_now = Accepted::beside(&after.config)?;
        let response = before.config.raw.change_check.clone().unwrap_or_default();

        let is_same_config = before.config.asks_the_same_as(&after.config);
        let (old_rules, new_rules) = if is_same_config {
            (None, Comparison { before, after })
        } else {
            let old_rules =
                self.compare_by_old_rules(before, &after, options, base_options, base, &recorded)?;
            let back = base.renames.iter();
            let back = back.map(|(old, new)| (new.as_path(), old.as_path()));
            let back = back.collect();
            let before = self.run_before(options, project, base, back)?;
            (Some(old_rules), Comparison { before, after })
        };

        let mut findings = new_rules.worse(&recorded);
        let known = new_rules.after.report.findings.len() - findings.len();
        let mut loosened = Vec::new();
        let mut lowered = Vec::new();
        if let Some(old_rules) = &old_rules {
            let worse = old_rules.worse(&recorded);
            (loosened, lowered) = new_rules.hidden_by_config(&mut findings, worse);
        }
        loosened.extend(new_rules.hidden_by_baseline(&mut findings, &recorded, &accepted_now));
        let ignored = hidden_by_comments(old_rules.as_ref(), &new_rules, &recorded);

        let mut report = new_rules.into_report();
        report.known = known;
        report.suppressed = report.suppressed.saturating_sub(ignored.len());
        report.findings = findings;
        if !is_same_config && loosened.is_empty() {
            let note = "this change edits the config, and that hides no new finding";
            report.notes.push(note.into());
        }
        let is_allowed = |response| base.allow_loosened || response == Some(Response::Report);
        if is_allowed(response.loosened_rules) {
            // The new rules still warn about these.
            report.findings.extend(lowered);
        }
        for (hidden, response) in [
            (loosened, response.loosened_rules),
            (ignored, response.ignore_comments),
        ] {
            let list = if is_allowed(response) {
                &mut report.allowed
            } else {
                &mut report.findings
            };
            list.extend(hidden);
        }
        Ok(report)
    }

    /// Check the new code by the config from before the change. A file that left its
    /// directory is judged by the settings of its old and of its new place. New code in it
    /// may do what either of them allows.
    fn compare_by_old_rules(
        &self,
        before: Checked,
        after: &Checked,
        options: &CheckOptions,
        base_options: &CheckOptions,
        base: &Base,
        recorded: &Accepted,
    ) -> Result<Comparison, FacadeError> {
        let root = &options.project_root;
        let roots = after.config.raw.roots.iter();
        let renames = base.renames.iter();
        let mut now = Code {
            root,
            named_root: root,
            has_all_roots: false,
            moved: renames.map(|(old, new)| (&**old, &**new)).collect(),
            is_changed: true,
            follows_files: true,
            new_roots: roots.map(|root| plain(Path::new(root))).collect(),
        };
        let mut old_rules = Comparison {
            before,
            after: self.run(&now, base_options)?,
        };
        let moved: BTreeSet<&PathBuf> = base.renames.values().collect();
        let has_moved = |finding: &Finding| {
            finding
                .file
                .as_ref()
                .is_some_and(|file| moved.contains(file))
        };
        if old_rules.worse(recorded).iter().any(has_moved) {
            now.follows_files = false;
            let other = self.run(&now, base_options)?.report.findings;
            let is_in_both = |finding: &Finding| {
                !has_moved(finding) || other.iter().any(|it| is_same_finding(finding, it))
            };
            old_rules.after.report.findings.retain(is_in_both);
        }
        Ok(old_rules)
    }

    /// Check the old code, and name its files as the change does. `moved` is for the
    /// config of the change, and `project` is the root of the new code.
    fn run_before(
        &self,
        options: &CheckOptions,
        project: &Path,
        base: &Base,
        moved: Vec<(&Path, &Path)>,
    ) -> Result<Checked, FacadeError> {
        let code = Code {
            root: &base.project_root,
            named_root: project,
            has_all_roots: false,
            moved,
            is_changed: false,
            follows_files: true,
            new_roots: Vec::new(),
        };
        let mut checked = self.run(&code, options)?;
        let findings = checked.report.findings.iter_mut();
        for finding in findings.chain(checked.accepted.iter_mut().map(|(finding, _)| finding)) {
            follow_rename(finding, &base.renames);
        }
        if let Some(paths) = &mut checked.paths {
            paths.follow_renames(&base.renames);
        }
        let diagnostics = checked.report.diagnostics.iter_mut();
        let files = diagnostics
            .map(|diagnostic| &mut diagnostic.file)
            .chain(checked.comments.iter_mut().map(|comment| &mut comment.file));
        for file in files {
            if let Some(new) = base.renames.get(file) {
                file.clone_from(new);
            }
        }
        Ok(checked)
    }
}

impl Accepted {
    /// Load the baseline beside this config.
    fn beside(config: &LoadedConfig) -> Result<Self, FacadeError> {
        Ok(Self {
            baseline: Baseline::load(&Baseline::path_for(&config.path))?.unwrap_or_default(),
            growth: config.raw.baseline_growth(),
        })
    }
}

impl Comparison {
    /// The findings that are new or got worse. The allowance is that of the base.
    fn worse(&self, recorded: &Accepted) -> Vec<Finding> {
        let before = Baseline::from_findings(&self.before.report.findings);
        let mut findings = self.after.report.findings.clone();
        before.drop_known(&mut findings, &recorded.baseline, recorded.growth);
        for finding in &mut findings {
            finding.change.get_or_insert(Change::New);
        }
        findings
    }

    /// Take out the findings that only the baseline of the change accepts.
    fn hidden_by_baseline(
        &self,
        findings: &mut Vec<Finding>,
        before: &Accepted,
        after: &Accepted,
    ) -> Vec<Finding> {
        let all = &self.after.report.findings;
        let was_accepted = before.baseline.accepted(all, before.growth);
        let is_accepted = after.baseline.accepted(all, after.growth);
        let hidden: Vec<&Finding> = all
            .iter()
            .zip(was_accepted.into_iter().zip(is_accepted))
            .filter(|(_, (before, now))| *now && !before)
            .map(|(finding, _)| finding)
            .collect();
        let (loosened, open): (Vec<_>, Vec<_>) = std::mem::take(findings)
            .into_iter()
            .partition(|finding| hidden.iter().any(|other| is_same_finding(finding, other)));
        *findings = open;
        let note = "the changed baseline accepts it";
        let loosened = loosened.into_iter();
        loosened
            .map(|finding| finding.hidden_by(Change::Loosened, note))
            .collect()
    }

    /// Of the findings that are `worse` under the old rules, those that the new
    /// rules do not report, or not as severely. Those that they still report as a
    /// warning are taken out of `findings` and returned as well.
    fn hidden_by_config(
        &self,
        findings: &mut Vec<Finding>,
        worse: Vec<Finding>,
    ) -> (Vec<Finding>, Vec<Finding>) {
        let mut loosened = Vec::new();
        let mut lowered = Vec::new();
        for finding in worse {
            let is_same = |other: &&Finding| is_same_finding(&finding, other);
            let now = self.after.report.findings.iter().find(is_same);
            let note = match now.map(|now| now.severity) {
                None => "the changed config accepts it",
                Some(Severity::Warn) if finding.severity == Severity::Error => {
                    "the changed config lowers it to a warning"
                }
                Some(_) => {
                    add_missing(findings, finding);
                    continue;
                }
            };
            let all = std::mem::take(findings).into_iter();
            let (same, others): (Vec<_>, Vec<_>) =
                all.partition(|other| is_same_finding(&finding, other));
            *findings = others;
            lowered.extend(same);
            loosened.push(finding.hidden_by(Change::Loosened, note));
        }
        (loosened, lowered)
    }

    /// The report about the new code, without the parse problems of the old one.
    fn into_report(self) -> CheckReport {
        let mut report = self.after.report;
        let mut known = self.before.report.diagnostics;
        report.diagnostics.retain(|diagnostic| {
            let index = known.iter().position(|other| {
                (&diagnostic.file, &diagnostic.message) == (&other.file, &other.message)
            });
            index.map(|index| known.swap_remove(index)).is_none()
        });
        report
    }
}

/// A lower limit can turn a new finding of the old rules into a known one.
fn add_missing(findings: &mut Vec<Finding>, finding: Finding) {
    let mut listed = findings.iter();
    if !listed.any(|other| is_same_finding(&finding, other)) {
        findings.push(finding);
    }
}
