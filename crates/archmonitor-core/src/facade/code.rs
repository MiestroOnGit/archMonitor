use super::CheckOptions;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

/// One version of the code of a project.
pub(super) struct Code<'a> {
    pub(super) root: &'a Path,
    /// Whether a source root that is missing is an error. An old version lacks what
    /// the change or a build adds.
    pub(super) has_all_roots: bool,
    /// Where files are here that have another place in the version of the config,
    /// as pairs of that place and this one.
    pub(super) moved: Vec<(&'a Path, &'a Path)>,
}

impl<'a> Code<'a> {
    /// The code as it is now, for its own config.
    pub(super) fn current(options: &'a CheckOptions) -> Self {
        Self {
            root: &options.project_root,
            has_all_roots: true,
            moved: Vec::new(),
        }
    }

    /// The source roots of a config, also by the names that they have in this version.
    pub(super) fn roots(&self, roots: &[String]) -> Vec<String> {
        let mut named = Vec::new();
        for root in roots {
            named.push(root.clone());
            if !self.root.join(root).exists() {
                named.extend(self.moved_root(Path::new(root)));
            }
        }
        named
    }

    /// `lib` for `src`, if `src/api/a.py` is `lib/api/a.py` here.
    fn moved_root(&self, root: &Path) -> BTreeSet<String> {
        // `./src` is `src`.
        let parts = root.components();
        let root: PathBuf = parts.filter(|part| *part != Component::CurDir).collect();
        let moved = self.moved.iter().filter_map(|(there, here)| {
            let inside = there.strip_prefix(&root).ok()?;
            let depth = inside.components().count();
            let is_whole = here.ends_with(inside);
            let new = here.ancestors().nth(depth).filter(|_| is_whole)?;
            let is_project = new.as_os_str().is_empty();
            Some(if is_project { "." } else { new.to_str()? }.to_string())
        });
        moved.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_root_goes_by_its_new_name() {
        let moved = [("src/api/a.py", "lib/api/a.py"), ("src/b.py", "lib/c.py")];
        let moved = moved.map(|(there, here)| (Path::new(there), Path::new(here)));
        let code = Code {
            root: Path::new("no-such-directory"),
            has_all_roots: false,
            moved: moved.to_vec(),
        };
        let roots = |root: &str| code.roots(&[root.to_string()]);
        assert_eq!(roots("src"), ["src", "lib"]);
        assert_eq!(roots("./src/api"), ["./src/api", "lib/api"]);
        assert_eq!(roots("other"), ["other"]);
    }
}
