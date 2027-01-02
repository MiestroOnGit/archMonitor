//! A missing resolution cannot prove an orphan. These possible targets
//! suppress reachability findings only. They never become dependency edges.
use super::Files;
use archmonitor_plugin_api::UnresolvedDependency;
use std::path::Path;

pub(super) fn candidates<'a, 'b>(
    item: &'b UnresolvedDependency,
    files: &'b Files<'a>,
) -> impl Iterator<Item = &'a Path> + 'b
where
    'a: 'b,
{
    let origin = files.get(item.from_file.as_path());
    let target = item
        .target
        .strip_prefix("unresolved macro expansion: ")
        .unwrap_or(&item.target);
    let target = target.strip_prefix("mod ").unwrap_or(target);
    let leaf = target
        .trim_matches(['"', '<', '>'])
        .rsplit('/')
        .next()
        .unwrap_or("");
    files.iter().filter_map(move |(&path, kind)| {
        if origin != Some(kind) {
            return None;
        }
        let name = path.file_name()?.to_str()?;
        let stem = path.file_stem()?.to_str()?;
        let directory = || path.parent()?.file_name()?.to_str();
        let possible = match *kind {
            "rust" => rust_target(name, stem, directory(), target),
            "python" => {
                let module = target.rsplit('.').next()?;
                stem == module || (name == "__init__.py" && directory() == Some(module))
            }
            "ecma" => {
                let expected = leaf.strip_suffix(".js").unwrap_or(leaf);
                stem == expected || name == leaf || (stem == "index" && directory() == Some(leaf))
            }
            _ => name == leaf,
        };
        possible.then_some(path)
    })
}

fn rust_target(name: &str, stem: &str, directory: Option<&str>, target: &str) -> bool {
    if target == "include!(unresolved expansion)" {
        return true;
    }
    if let Some(path) = target
        .strip_prefix("include!(\"")
        .and_then(|path| path.strip_suffix("\")"))
    {
        return Path::new(path).file_name().and_then(|file| file.to_str()) == Some(name);
    }
    stem == target || (name == "mod.rs" && directory == Some(target))
}
