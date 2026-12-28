//! Rust modules, and what the code imports from them.

use crate::paths::named_children;
use archmonitor_plugin_api::SourceFile;
use extract_common::usage::{module_of_file, Import, Imported, ModuleRules, PlainNames};
use extract_common::{node_text, Node};

/// Stands for the directory of a crate's code in the path of a module.
const CRATE: &str = "crate";

pub(super) const RULES: ModuleRules = ModuleRules {
    is_library: |_, path| {
        let first = path.first().map_or("", String::as_str);
        ["alloc", "core", "std"].contains(&first)
    },
    root: Some(CRATE),
    is_named: is_module,
    plain_names: PlainNames::ByImport,
    has_reexports: true,
    has_shared_files: false,
};

/// The path in front of a name.
#[derive(Clone, Debug, Default)]
struct Path {
    names: Vec<String>,
    /// Whether it starts at `crate`, `self`, or `super`.
    is_ours: bool,
}

/// The names that a `use` gives the code around it.
pub(super) fn imports(declaration: Node<'_>, source: &str) -> Vec<Import> {
    let mut found = Vec::new();
    if let Some(argument) = declaration.child_by_field_name("argument") {
        read(argument, source, &Path::default(), &mut found);
    }
    let is_shared = named_children(declaration)
        .iter()
        .any(|it| it.kind() == "visibility_modifier");
    for import in &mut found {
        import.is_shared = is_shared;
    }
    found
}

fn read(tree: Node<'_>, source: &str, before: &Path, found: &mut Vec<Import>) {
    let field = |name| tree.child_by_field_name(name);
    match tree.kind() {
        "scoped_use_list" => {
            let mut path = before.clone();
            path.extend(field("path"), source);
            if let Some(list) = field("list") {
                read(list, source, &path, found);
            }
        }
        "use_list" => {
            for part in named_children(tree) {
                read(part, source, before, found);
            }
        }
        "use_wildcard" => {
            let mut path = before.clone();
            path.extend(tree.named_child(0), source);
            found.push(path.import("*".into(), Imported::Everything));
        }
        "use_as_clause" => {
            let alias = field("alias").map(|it| node_text(it, source).to_string());
            found.extend(before.item(field("path"), source).map(|import| Import {
                name: alias.unwrap_or_default(),
                ..import
            }));
        }
        _ => found.extend(before.item(Some(tree), source)),
    }
}

impl Path {
    fn extend(&mut self, path: Option<Node<'_>>, source: &str) {
        let Some(path) = path else {
            return;
        };
        match path.kind() {
            "crate" | "self" | "super" => self.is_ours = true,
            "scoped_identifier" => {
                self.extend(path.child_by_field_name("path"), source);
                self.extend(path.child_by_field_name("name"), source);
            }
            _ => self.names.push(node_text(path, source).to_string()),
        }
    }

    /// The import of the last name of `path`. `self` is the module in front of it.
    fn item(&self, path: Option<Node<'_>>, source: &str) -> Option<Import> {
        let is_module = path?.kind() == "self";
        let mut whole = self.clone();
        whole.extend(path, source);
        if is_module {
            whole.is_ours = self.is_ours;
            let name = whole.names.last()?.clone();
            return Some(whole.import(name, Imported::Module));
        }
        let item = whole.names.pop()?;
        Some(whole.import(item.clone(), Imported::ItemOrModule(item)))
    }

    fn import(self, name: String, what: Imported) -> Import {
        Import {
            name,
            module: self.names,
            is_ours: self.is_ours,
            what,
            is_shared: true,
        }
    }
}

/// The module of a file, behind the directory of its crate.
pub(super) fn module(file: &SourceFile) -> Vec<String> {
    let mut module = module_of_file(file, &["lib", "main", "mod"]);
    for part in &mut module {
        *part = match part.as_str() {
            "src" => CRATE.to_string(),
            _ => part.replace('-', "_"),
        };
    }
    module
}

/// Whether a path such as `shop::order` names the module of a file. Only `Cargo.toml` has the
/// name of the crate, which is mostly like the one of its directory.
fn is_module(module: &[String], path: &[String]) -> bool {
    let Some(root) = module.iter().rposition(|part| part == CRATE) else {
        return module.ends_with(path);
    };
    let (directories, inner) = (&module[..root], &module[root + 1..]);
    let is_crate = |name: &String| {
        let directory = directories.last();
        directory.is_none_or(|it| it.ends_with(name.as_str()) || name.ends_with(it.as_str()))
    };
    let is_inside = path
        .split_first()
        .is_some_and(|(first, rest)| rest == inner && is_crate(first));
    is_inside || inner.ends_with(path)
}
