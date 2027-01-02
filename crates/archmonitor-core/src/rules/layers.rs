//! Which packages a name in `layers` or `may_depend_on` covers.

pub(super) mod namespace_matches_folders;
use crate::scope::PackageNames;

/// Whether a package is in a layer. A layer with a `/` is a path and covers the
/// directory and the packages below it. Any other one is a name: it matches the
/// package of that name, and one word matches a part of a name or path anywhere.
pub(crate) fn package_is_in_layer(package: &PackageNames<'_>, layer: &str) -> bool {
    if layer.contains('/') {
        return lies_in(&package.path, layer) || lies_in(&package.name, layer);
    }
    let is_part = |part: &str| part == layer;
    package.name == layer
        || package.name.split(['.', '/', ':']).any(is_part)
        || package.path.split('/').any(is_part)
}

/// Whether `path` is the directory `layer` or lies below it. The directory may
/// start anywhere in the path, so `api/web` covers `src/api/web/forms`.
fn lies_in(path: &str, layer: &str) -> bool {
    let mut rest = path;
    loop {
        let below = rest.strip_prefix(layer);
        if below.is_some_and(|below| below.is_empty() || below.starts_with('/')) {
            return true;
        }
        match rest.split_once('/') {
            Some((_, inner)) => rest = inner,
            None => return false,
        }
    }
}

/// The layer of a package. When several match, the longest one wins, which is the
/// deepest one of paths such as `src/api` and `src/api/web`.
pub(crate) fn matching_layer<'a>(
    package: &PackageNames<'_>,
    layers: &'a [String],
) -> Option<&'a str> {
    layers
        .iter()
        .filter(|layer| package_is_in_layer(package, layer))
        .max_by_key(|layer| layer.len())
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::lies_in;

    #[test]
    fn a_path_covers_its_directory_and_what_is_below() {
        for (path, layer) in [
            ("src/api", "src/api"),
            ("src/api/web", "src/api"),
            ("src/api/web/forms", "src/api"),
            ("services/shop/src/api", "src/api"),
            ("services/shop/src/api/web", "src/api"),
            ("../legacy/api/web", "../legacy/api"),
        ] {
            assert!(lies_in(path, layer), "{path} in {layer}");
        }
        for (path, layer) in [
            ("src/apis", "src/api"),
            ("src/api2/web", "src/api"),
            ("lib/src/apis/web", "src/api"),
            ("xsrc/api", "src/api"),
            ("src", "src/api"),
            ("src/web/api", "src/api"),
        ] {
            assert!(!lies_in(path, layer), "{path} in {layer}");
        }
    }
}
