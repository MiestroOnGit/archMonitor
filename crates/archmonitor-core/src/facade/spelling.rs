//! Find the path by which the graph knows a file. A link can give it several.

use super::{CheckOptions, Pipeline};
use archmonitor_plugin_api::slash_path;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct Spelling {
    project_root: PathBuf,
    /// The source roots, relative to the project, with where they really are.
    roots: Vec<(PathBuf, PathBuf)>,
    /// The files of the graph, and all directories above them.
    known: BTreeSet<PathBuf>,
}

impl Spelling {
    pub(super) fn new(options: &CheckOptions, pipeline: &Pipeline) -> Self {
        let project_root = &options.project_root;
        let roots = pipeline.config.raw.roots.iter().filter_map(|root| {
            let real = project_root.join(root).canonicalize().ok()?;
            Some((Path::new(root).components().collect(), real))
        });
        let files = pipeline.graph.files.iter();
        let known = files.flat_map(|file| file.path.ancestors().map(Path::to_path_buf));
        Self {
            project_root: project_root.clone(),
            roots: roots.collect(),
            known: known.collect(),
        }
    }

    /// The spelling of `path` that leads the farthest into the graph.
    pub(super) fn in_graph(&self, path: &str) -> String {
        let typed = Path::new(path);
        let mut spellings = vec![typed.to_path_buf()];
        if let Some(real) = real_path(&self.project_root.join(typed)) {
            let project = self.project_root.canonicalize().ok();
            let from_project = project.and_then(|it| Some(real.strip_prefix(it).ok()?.into()));
            spellings.extend(from_project);
            let below = self.roots.iter();
            spellings.extend(below.filter_map(|(root, place)| {
                let inside = real.strip_prefix(place).ok()?;
                Some(root.join(inside))
            }));
        }
        let unknown_parts = |spelling: &PathBuf| {
            let mut above = spelling.ancestors();
            above.position(|directory| self.known.contains(directory))
        };
        let best = spellings
            .iter()
            .min_by_key(|it| unknown_parts(it).unwrap_or(usize::MAX));
        slash_path(best.unwrap_or(&spellings[0]))
    }
}

/// Follow the links in the part of the path that exists, and keep the rest.
fn real_path(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|above| {
        let full = above.canonicalize().ok()?;
        let rest = path.strip_prefix(above).ok()?;
        Some(full.components().chain(rest.components()).collect())
    })
}
