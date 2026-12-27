//! Go packages, and how the code names them.

use archmonitor_plugin_api::SourceFile;
use extract_common::usage::{module_of_file, Import, Imported, ModuleRules, Place, PlainNames};
use extract_common::{node_text, Node};

/// The first names of the packages that Go itself has.
const STANDARD_PACKAGES: &[&str] = &[
    "archive",
    "bufio",
    "bytes",
    "cmp",
    "compress",
    "container",
    "context",
    "crypto",
    "database",
    "debug",
    "embed",
    "encoding",
    "errors",
    "expvar",
    "flag",
    "fmt",
    "go",
    "hash",
    "html",
    "image",
    "index",
    "io",
    "iter",
    "log",
    "maps",
    "math",
    "mime",
    "net",
    "os",
    "path",
    "plugin",
    "reflect",
    "regexp",
    "runtime",
    "slices",
    "sort",
    "strconv",
    "strings",
    "structs",
    "sync",
    "syscall",
    "testing",
    "text",
    "time",
    "unicode",
    "unique",
    "unsafe",
    "weak",
];

pub(super) const RULES: ModuleRules = ModuleRules {
    plain_names: PlainNames::OnlyByImport,
    has_reexports: false,
    has_shared_files: true,
    root: None,
    // The directory and the package may have different names.
    is_named: |module, path| {
        module
            .iter()
            .rev()
            .take(2)
            .any(|it| Some(it) == path.last())
    },
    is_library: |_, path| {
        let first = path.first().map_or("", String::as_str);
        STANDARD_PACKAGES.contains(&first)
    },
};

/// The directory and the package.
pub(super) fn module(file: &SourceFile, root: Node<'_>) -> Vec<String> {
    let mut path = module_of_file(file, &[]);
    path.pop();
    let children = root.named_children(&mut root.walk()).collect::<Vec<_>>();
    let package = children.iter().find(|it| it.kind() == "package_clause");
    let name = package.and_then(|it| it.named_child(0));
    path.extend(name.map(|name| node_text(name, &file.contents).to_string()));
    path
}

/// The package that an import gives a name.
pub(super) fn import_of(place: &Place<'_, '_>) -> Option<Import> {
    let node = place.node;
    if node.kind() != "import_spec" {
        return None;
    }
    let path = node.child_by_field_name("path")?;
    let path = node_text(path, place.source).trim_matches(['"', '`']);
    let is_version = |part: &str| {
        let digits = part.strip_prefix('v').unwrap_or("");
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    };
    let mut module: Vec<String> = path.split('/').map(str::to_string).collect();
    module.pop_if(|last| is_version(last));
    let name = node.child_by_field_name("name");
    let name = name.map(|it| node_text(it, place.source).to_string());
    if name.as_deref() == Some(".") {
        return Some(Import::everything(module));
    }
    let name = name.or_else(|| module.last().cloned())?;
    Some(Import::new(name, module, Imported::Module))
}
