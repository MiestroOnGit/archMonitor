//! Comments that accept forbidden paths. A path goes through many files, so whether a
//! new comment hides a new one shows only without that comment.

use super::change::PackageNames;
use super::Checked;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::open_paths;
use crate::suppressions::{Comment, Suppressions};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const RULE: &str = "forbidden_dependencies";

/// One checked version of the code that has comments about forbidden dependencies.
pub(super) struct PathComments {
    graph: Rc<ArchGraph>,
    policies: PolicyIndex,
    comments: Vec<PathComment>,
}

struct PathComment {
    comment: Comment,
    /// The imports that it accepts, as file, line, and what they name.
    imports: Vec<(PathBuf, u32, String)>,
    /// The file under its new name, if the change renamed it.
    file: PathBuf,
}

impl PathComments {
    pub(super) fn new(
        graph: Rc<ArchGraph>,
        policies: PolicyIndex,
        suppressions: Suppressions,
    ) -> Option<Self> {
        let edges = graph.edges.iter();
        let edges = edges.map(|it| (&it.from_file, it.line, &it.raw_target));
        let libraries = graph.unresolved.iter();
        let libraries = libraries.map(|it| (&it.from_file, it.line, &it.target));
        let accepted = &graph.accepted_paths;
        let imports: Vec<_> = edges
            .chain(libraries)
            .filter(|(file, line, _)| accepted.contains(&(file.to_path_buf(), *line)))
            .map(|(file, line, target)| {
                let import = (file.clone(), line, target.clone());
                ((file.as_path(), line), import)
            })
            .collect();
        let comments = suppressions.about(RULE, &imports).into_iter();
        let mut comments: Vec<PathComment> = comments
            .map(|(comment, imports)| PathComment {
                file: comment.file.clone(),
                comment,
                imports,
            })
            .collect();
        comments.sort_by(|left, right| left.comment.cmp(&right.comment));
        (!comments.is_empty()).then_some(Self {
            graph,
            policies,
            comments,
        })
    }

    pub(super) fn follow_renames(&mut self, renames: &HashMap<PathBuf, PathBuf>) {
        for comment in &mut self.comments {
            if let Some(new) = renames.get(&comment.file) {
                comment.file.clone_from(new);
            }
        }
    }

    /// The paths that are open with only those comments that `other` has as well.
    fn open_beside(&self, other: Option<&Self>) -> Vec<Finding> {
        let others = other.map_or(&[][..], |other| &other.comments);
        let mut groups: BTreeMap<(&Path, &str), Vec<&PathComment>> = BTreeMap::new();
        for comment in &self.comments {
            groups.entry(comment.key()).or_default().push(comment);
        }
        let mut accepted = BTreeSet::new();
        for (key, mut group) in groups {
            let same = others.iter().filter(|other| other.key() == key);
            let same: Vec<&PathComment> = same.collect();
            // Of several with the same text, those at the same imports are old.
            let shares_import =
                |comment: &&PathComment| same.iter().any(|other| comment.shares_import(other));
            group.sort_by_key(|comment| Reverse(shares_import(comment)));
            let kept = group.into_iter().take(same.len());
            let imports = kept.flat_map(|comment| &comment.imports);
            accepted.extend(imports.map(|(file, line, _)| (file.clone(), *line)));
        }
        self.graph
            .by_build(|view| open_paths(view, &self.policies, &accepted))
    }
}

impl PathComment {
    fn key(&self) -> (&Path, &str) {
        (&self.file, &self.comment.text)
    }

    fn shares_import(&self, other: &Self) -> bool {
        let mut imports = self.imports.iter();
        imports.any(|(.., name)| other.imports.iter().any(|(.., other)| name == other))
    }
}

/// The forbidden paths of two versions, both with only the comments that both have.
/// None if the new one has no comments, because those hide nothing then.
pub(super) fn paths_without_new_comments(
    before: &Checked,
    after: &Checked,
    names: &PackageNames,
) -> Option<(Vec<Finding>, Vec<Finding>)> {
    let now = after.paths.as_ref()?;
    let old = match &before.paths {
        Some(old) => {
            let mut open = old.open_beside(Some(now));
            names.rename_in(&mut open, |finding| finding);
            open
        }
        None => before.report.findings.clone(),
    };
    Some((old, now.open_beside(before.paths.as_ref())))
}
