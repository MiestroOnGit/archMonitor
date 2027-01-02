//! Paths written in code without a `use`, such as `crate::store::open()`.

use crate::index::ModuleIndex;
use crate::paths::{children, gated_children, line_of, path_segments, UseItem};
use crate::pending::{Collected, PendingUse};
use crate::uses::{resolve_use, ResolvedTarget};
use archmonitor_plugin_api::SourceFile;
use extract_common::{node_text, Node, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Attribute and type prefixes that look like crates but are part of the
/// toolchain or the language.
const NOT_CRATES: &[&str] = &[
    "clippy",
    "rustfmt",
    "rustdoc",
    "miri",
    "diagnostic",
    "bool",
    "char",
    "str",
    "f32",
    "f64",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
];

/// Names that a module already brings into scope with `use`.
#[derive(Default)]
struct Imports {
    /// Each name with the full path it stands for.
    names: BTreeMap<String, Vec<String>>,
    /// A glob import can supply any name, so unknown names prove nothing.
    glob: bool,
}

/// Collect inline paths of one file. Runs after `collect_file`, which records
/// the `use` items this pass needs.
pub(crate) fn collect_inline_paths(
    index: &ModuleIndex,
    file: &SourceFile,
    relative: &Path,
    tree: &Tree,
    collected: &mut Collected,
) {
    let Some(file_module) = index.file_module(relative) else {
        return;
    };
    let mut scan = InlineScan {
        index,
        source: &file.contents,
        file: relative,
        imports: imports_by_module(relative, collected),
        local_types: BTreeSet::new(),
        seen: BTreeSet::new(),
        found: Vec::new(),
        qualified: Vec::new(),
    };
    scan.collect_local_types(tree.root_node());
    let place = Place {
        module: &file_module.module,
        in_test: index.is_test_file(relative),
    };
    scan.visit(tree.root_node(), place, false);
    let found = scan.found;
    collected.uses.extend(found);
    collected.qualified_uses.extend(scan.qualified);
}

fn imports_by_module(file: &Path, collected: &Collected) -> BTreeMap<String, Imports> {
    let mut modules: BTreeMap<String, Imports> = BTreeMap::new();
    for pending in collected.uses.iter().filter(|item| item.from_file == file) {
        let imports = modules.entry(pending.from_module.clone()).or_default();
        if pending.item.wildcard {
            imports.glob = true;
        }
        let segments = &pending.item.segments;
        if let Some(name) = pending.item.alias.as_ref().or(segments.last()) {
            imports.names.insert(name.clone(), segments.clone());
        }
    }
    modules
}

/// Where a path is written.
#[derive(Clone, Copy)]
struct Place<'a> {
    module: &'a str,
    /// Only a test build compiles this code.
    in_test: bool,
}

struct InlineScan<'a> {
    index: &'a ModuleIndex,
    source: &'a str,
    file: &'a Path,
    imports: BTreeMap<String, Imports>,
    /// Lower-case types such as `mode_t`, which look like crates.
    local_types: BTreeSet<String>,
    seen: BTreeSet<(String, u32, Vec<String>)>,
    found: Vec<PendingUse>,
    qualified: Vec<PendingUse>,
}

impl InlineScan<'_> {
    fn collect_local_types(&mut self, node: Node<'_>) {
        for child in children(node) {
            if matches!(
                child.kind(),
                "struct_item" | "enum_item" | "union_item" | "type_item" | "trait_item"
            ) {
                let name = child.child_by_field_name("name");
                let name = name.map(|name| node_text(name, self.source).to_string());
                self.local_types.extend(name);
            } else {
                self.collect_local_types(child);
            }
        }
    }

    /// `in_path` is set for the left part of a path that was already recorded.
    fn visit(&mut self, node: Node<'_>, place: Place<'_>, in_path: bool) {
        match node.kind() {
            "use_declaration" | "extern_crate_declaration" | "visibility_modifier" => {}
            "mod_item" => self.visit_mod(node, place),
            "token_tree" => self.visit_tokens(node, place),
            "scoped_identifier" | "scoped_type_identifier" => {
                if !in_path && path_starts_with_identifier(node) {
                    self.record(place, line_of(node), path_segments(node, self.source));
                }
                self.visit_path_parts(node, place);
            }
            "generic_type" if in_path => self.visit_path_parts(node, place),
            _ => self.visit_children(node, place),
        }
    }

    fn visit_children(&mut self, node: Node<'_>, place: Place<'_>) {
        for (child, gated) in gated_children(node, self.source) {
            let in_test = place.in_test || gated;
            self.visit(child, Place { in_test, ..place }, false);
        }
    }

    fn visit_path_parts(&mut self, node: Node<'_>, place: Place<'_>) {
        for child in children(node) {
            let on_path = matches!(
                child.kind(),
                "scoped_identifier" | "scoped_type_identifier" | "generic_type"
            );
            self.visit(child, place, on_path);
        }
    }

    fn visit_mod(&mut self, node: Node<'_>, place: Place<'_>) {
        let (Some(name), Some(body)) = (
            node.child_by_field_name("name"),
            node.child_by_field_name("body"),
        ) else {
            return;
        };
        let module = format!("{}::{}", place.module, node_text(name, self.source));
        let module = module.as_str();
        self.visit_children(body, Place { module, ..place });
    }

    /// Macro input is a flat token list, so join `a :: b` runs by hand.
    fn visit_tokens(&mut self, node: Node<'_>, place: Place<'_>) {
        let mut path = TokenPath::default();
        let mut after_colons = false;
        let mut previous = "";
        for child in children(node) {
            let text = node_text(child, self.source);
            let before = std::mem::replace(&mut previous, text);
            if text == "::" && (path.segments.is_empty() && ends_unknown_name(before)) {
                path.unknown_start = true;
            }
            if text == "::" && (path.unknown_start || !path.segments.is_empty()) {
                after_colons = true;
                continue;
            }
            let name = token_name(child, text);
            if name.is_none() || !after_colons {
                self.record_tokens(place, std::mem::take(&mut path));
                path.line = line_of(child);
            }
            after_colons = false;
            path.segments.extend(name.map(str::to_string));
            if child.kind() == "token_tree" {
                self.visit_tokens(child, place);
            }
        }
        self.record_tokens(place, path);
    }

    fn record_tokens(&mut self, place: Place<'_>, path: TokenPath) {
        if !path.unknown_start {
            self.record(place, path.line, path.segments);
        }
    }

    fn record(&mut self, place: Place<'_>, line: u32, segments: Vec<String>) {
        if segments.len() < 2
            || !self
                .seen
                .insert((place.module.to_string(), line, segments.clone()))
        {
            return;
        }
        let imports = self.imports.get(place.module);
        let imported = imports.and_then(|imports| imports.names.get(&segments[0]));
        let Some(imported) = imported.cloned() else {
            let pending = self.pending(place, line, segments);
            if self.names_a_dependency(&pending) {
                self.found.push(pending);
            }
            return;
        };
        // The `use` line is already an edge to what it names. `store::db::open()`
        // after `use crate::store` reaches one module further.
        let full = [&imported, &segments[1..]].concat();
        let used = self.resolved_module(&self.pending(place, line, imported));
        let pending = self.pending(place, line, full);
        let reached = self.resolved_module(&pending);
        if reached.is_some() && reached != used {
            self.found.push(pending);
        } else if reached.is_some() {
            self.qualified.push(pending);
        }
    }

    fn pending(&self, place: Place<'_>, line: u32, segments: Vec<String>) -> PendingUse {
        PendingUse {
            ranges: Vec::new(),
            from_module: place.module.to_string(),
            from_file: self.file.to_path_buf(),
            line,
            item: UseItem {
                segments,
                alias: None,
                wildcard: false,
            },
            in_test: place.in_test,
        }
    }

    fn resolved_module(&self, pending: &PendingUse) -> Option<String> {
        match resolve_use(self.index, pending) {
            ResolvedTarget::Package { module, .. } => Some(module),
            _ => None,
        }
    }

    fn names_a_dependency(&self, pending: &PendingUse) -> bool {
        match resolve_use(self.index, pending) {
            ResolvedTarget::Package { .. } => true,
            ResolvedTarget::External => self.looks_like_crate(pending),
            ResolvedTarget::Missing => false,
        }
    }

    fn looks_like_crate(&self, pending: &PendingUse) -> bool {
        let name = &pending.item.segments[0];
        let glob = self
            .imports
            .get(&pending.from_module)
            .is_some_and(|imports| imports.glob);
        !glob
            && name.starts_with(|ch: char| ch.is_ascii_lowercase())
            && !NOT_CRATES.contains(&name.as_str())
            && !self.local_types.contains(name)
    }
}

/// A path in macro input.
#[derive(Default)]
struct TokenPath {
    segments: Vec<String>,
    line: u32,
    /// `$x::name` and `<T>::name` do not start with a name this scan can follow.
    unknown_start: bool,
}

fn ends_unknown_name(token: &str) -> bool {
    token == ">" || (token.starts_with('$') && token != "$crate")
}

fn token_name<'a>(token: Node<'_>, text: &'a str) -> Option<&'a str> {
    match token.kind() {
        "identifier" | "crate" | "self" | "super" => Some(text),
        "metavariable" if text == "$crate" => Some("crate"),
        _ => None,
    }
}

/// False for `<T as Trait>::name`, whose first part is a type and not a path.
fn path_starts_with_identifier(node: Node<'_>) -> bool {
    match node.child_by_field_name("path") {
        Some(path) => match path.kind() {
            "scoped_identifier" | "scoped_type_identifier" => path_starts_with_identifier(path),
            "generic_type" => path.child_by_field_name("type").is_some_and(|inner| {
                inner.kind() == "type_identifier" || path_starts_with_identifier(inner)
            }),
            "bracketed_type" => false,
            _ => true,
        },
        // `::std::mem` has no path before the first `::`.
        None => true,
    }
}
