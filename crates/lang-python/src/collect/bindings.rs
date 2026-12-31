//! Only follow simple aliases and literal imports through stable bindings.
//! A parameter or a later assignment shadows the name in the whole function.
use super::FileCollector;
use crate::pending::{ImportedName, Importer, PendingImport};
use crate::syntax::{base_token, import_name_and_alias, line_of, parameter_name};
use archmonitor_plugin_api::Site;
use extract_common::{node_text, walk_named};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

#[derive(Default)]
struct Bindings {
    writes: HashMap<usize, HashMap<String, usize>>,
    wildcard: HashSet<usize>,
    importlib: HashMap<usize, usize>,
    from_imports: Vec<ImportedName>,
}

impl FileCollector<'_> {
    pub(super) fn collect_bindings(&mut self, root: Node<'_>) {
        let runtime = self.source.contains("__import__") || self.source.contains("import_module");
        if !runtime && self.links.is_none() {
            return;
        }
        let mut bindings = Bindings::default();
        let mut calls = Vec::new();
        let mut aliases = Vec::new();
        walk_named(root, &mut |node| {
            bindings.record(node, self.source);
            if runtime && node.kind() == "call" {
                calls.push(node);
            }
            if self.links.is_some() && matches!(node.kind(), "assignment" | "type_alias_statement")
            {
                aliases.push(node);
            }
        });
        if self.links.is_some() && !bindings.wildcard.contains(&root.id()) {
            let mut imports = std::mem::take(&mut bindings.from_imports);
            imports.retain(|item| bindings.count(root.id(), &item.binding) == 1);
            if !imports.is_empty() {
                self.pending
                    .from_imports
                    .insert(self.file.relative_path.clone(), imports);
            }
        }
        for node in aliases {
            if let Some(alias) = bindings.alias(node, self.source) {
                let site =
                    |token: Node<'_>| Site::new(&self.file.relative_path, token.byte_range());
                self.pending
                    .type_aliases
                    .push((site(alias.0), site(alias.1)));
            }
        }
        for call in calls {
            let Some((runtime, module)) = bindings.literal(call, self.source) else {
                continue;
            };
            self.pending.imports.push(PendingImport {
                from_file: self.file.relative_path.clone(),
                sites: Vec::new(),
                runtime: Some(runtime),
                from_package: self.package_id.clone(),
                line: line_of(call),
                module: module.to_owned(),
                relative_level: 0,
                type_only: self.is_for_type_checks(call),
                names: Vec::new(),
            });
        }
    }
}

impl Bindings {
    fn record(&mut self, node: Node<'_>, source: &str) {
        let field = |name| node.child_by_field_name(name);
        match node.kind() {
            "assignment"
            | "type_alias_statement"
            | "augmented_assignment"
            | "for_statement"
            | "for_in_clause" => {
                if let Some(left) = field("left") {
                    self.target(node, left, source);
                }
            }
            "named_expression" | "function_definition" | "class_definition" => {
                if let Some(name) = field("name") {
                    self.write(node, node_text(name, source));
                }
            }
            "parameters" | "lambda_parameters" => {
                let mut cursor = node.walk();
                let params = node.named_children(&mut cursor);
                for name in params.filter_map(|p| parameter_name(p, source)) {
                    self.write(node, &name);
                }
            }
            "import_statement" | "import_from_statement" => self.imports(node, source),
            "delete_statement" | "as_pattern_target" | "case_pattern" | "nonlocal_statement" => {
                self.target(node, node, source)
            }
            "global_statement" => {
                let mut root = node;
                while let Some(parent) = root.parent() {
                    root = parent;
                }
                self.target(root, node, source);
            }
            "wildcard_import" => {
                self.wildcard.insert(scope(node));
            }
            _ => {}
        }
    }

    fn imports(&mut self, node: Node<'_>, source: &str) {
        let module = node
            .child_by_field_name("module_name")
            .filter(|_| node.parent().is_some_and(|n| n.kind() == "module"));
        let mut cursor = node.walk();
        for name in node.children_by_field_name("name", &mut cursor) {
            let (original, binding) = import_name_and_alias(name, source);
            self.write(node, &binding);
            if let Some(module) = module {
                self.from_imports.push(ImportedName {
                    line: line_of(node),
                    module: node_text(module, source).to_owned(),
                    original,
                    binding,
                });
            }
            if node.kind() == "import_statement"
                && node_text(name, source) == "importlib"
                && node.parent().is_some_and(|n| {
                    matches!(n.kind(), "module" | "block")
                        && (n.kind() == "module"
                            || n.parent()
                                .is_some_and(|p| p.kind() == "function_definition"))
                })
            {
                self.importlib.insert(scope(node), node.end_byte());
            }
        }
    }

    fn target(&mut self, statement: Node<'_>, target: Node<'_>, source: &str) {
        walk_named(target, &mut |node| {
            if node.kind() == "identifier" {
                self.write(statement, node_text(node, source));
            }
        });
    }

    fn write(&mut self, statement: Node<'_>, name: &str) {
        let local = self.writes.entry(scope(statement)).or_default();
        *local.entry(name.to_owned()).or_default() += 1;
    }

    fn count(&self, id: usize, name: &str) -> usize {
        self.writes
            .get(&id)
            .and_then(|local| local.get(name))
            .copied()
            .unwrap_or(0)
    }

    fn alias<'a>(&self, node: Node<'a>, source: &str) -> Option<(Node<'a>, Node<'a>)> {
        let mut parent = node.parent()?;
        if parent.kind() == "expression_statement" {
            parent = parent.parent()?;
        }
        if parent.kind() != "module" || self.wildcard.contains(&parent.id()) {
            return None;
        }
        let (left, right) = assignment(node, source)?;
        if left.kind() != "identifier" || self.count(parent.id(), node_text(left, source)) != 1 {
            return None;
        }
        let mut root = right;
        while root.kind() == "attribute" {
            root = root.child_by_field_name("object")?;
        }
        if root.kind() != "identifier" || self.count(parent.id(), node_text(root, source)) > 1 {
            return None;
        }
        Some((left, base_token(right)?))
    }

    fn literal<'a>(&self, call: Node<'_>, source: &'a str) -> Option<(Importer, &'a str)> {
        let callee = node_text(call.child_by_field_name("function")?, source);
        let (binding, importer) = match callee {
            "importlib.import_module" => ("importlib", Importer::Importlib),
            "__import__" => ("__import__", Importer::Builtin),
            _ => return None,
        };
        let mut node = call;
        let mut verified = matches!(importer, Importer::Builtin);
        while let Some(parent) = node.parent() {
            let count = self.count(parent.id(), binding);
            if self.wildcard.contains(&parent.id()) || count > 1 {
                return None;
            }
            if count == 0 {
                node = parent;
                continue;
            }
            if verified || *self.importlib.get(&parent.id())? > call.start_byte() {
                return None;
            }
            verified = true;
            break;
        }
        verified.then_some((importer, literal_argument(call, source)?))
    }
}

fn assignment<'a>(node: Node<'a>, source: &str) -> Option<(Node<'a>, Node<'a>)> {
    if let Some(annotation) = node.child_by_field_name("type") {
        if !matches!(
            node_text(annotation, source),
            "TypeAlias" | "typing.TypeAlias" | "typing_extensions.TypeAlias"
        ) {
            return None;
        }
    }
    let unwrap = |n: Node<'a>| {
        if n.kind() == "type" {
            n.named_child(0)
        } else {
            Some(n)
        }
    };
    let left = unwrap(node.child_by_field_name("left")?)?;
    let right = unwrap(node.child_by_field_name("right")?)?;
    Some((left, right))
}

fn literal_argument<'a>(call: Node<'_>, source: &'a str) -> Option<&'a str> {
    let arguments = call.child_by_field_name("arguments")?;
    let mut cursor = arguments.walk();
    let mut values = arguments
        .named_children(&mut cursor)
        .filter(|n| !n.is_extra());
    let value = values.next()?;
    if values.next().is_some() || value.kind() != "string" || value.has_error() {
        return None;
    }
    let literal = node_text(value, source);
    let quote = literal.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let name = literal.strip_prefix(quote)?.strip_suffix(quote)?;
    name.split('.').all(identifier).then_some(name)
}

fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_alphanumeric())
}

fn scope(mut node: Node<'_>) -> usize {
    while let Some(parent) = node.parent() {
        if matches!(
            parent.kind(),
            "function_definition" | "class_definition" | "lambda" | "module"
        ) {
            return parent.id();
        }
        node = parent;
    }
    node.id()
}
