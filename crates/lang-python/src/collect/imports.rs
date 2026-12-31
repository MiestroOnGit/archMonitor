use super::FileCollector;
use crate::pending::PendingImport;
use crate::syntax::{import_name_and_alias, line_of, parse_from_module};
use archmonitor_plugin_api::Site;
use extract_common::walk_named;
use tree_sitter::Node;

impl FileCollector<'_> {
    pub(super) fn collect_imports(&mut self, root: Node<'_>) {
        walk_named(root, &mut |node| match node.kind() {
            "import_statement" => self.record_import_statement(node),
            "import_from_statement" => self.record_import_from(node),
            _ => {}
        });
        self.collect_bindings(root);
    }

    fn record_import_statement(&mut self, node: Node<'_>) {
        let line = line_of(node);
        let mut cursor = node.walk();
        for child in node.children_by_field_name("name", &mut cursor) {
            let (module, alias) = import_name_and_alias(child, self.source);
            if module.is_empty() {
                continue;
            }
            self.pending
                .aliases
                .entry(self.file.relative_path.clone())
                .or_default()
                .insert(alias.clone(), module.clone());
            let type_only = self.is_for_type_checks(node);
            self.pending.imports.push(PendingImport {
                from_file: self.file.relative_path.clone(),
                sites: self.import_sites(child),
                runtime: None,
                from_package: self.package_id.clone(),
                line,
                module,
                names: Vec::new(),
                relative_level: 0,
                type_only,
            });
        }
    }

    fn record_import_from(&mut self, node: Node<'_>) {
        let Some(module_node) = node.child_by_field_name("module_name") else {
            return;
        };
        let (relative_level, module) = parse_from_module(module_node, self.source);
        if module == "__future__" {
            return;
        }
        let names = self.collect_from_names(node, &module);
        let type_only = self.is_for_type_checks(node);
        self.pending.imports.push(PendingImport {
            from_file: self.file.relative_path.clone(),
            sites: self.import_sites(module_node),
            runtime: None,
            from_package: self.package_id.clone(),
            line: line_of(node),
            module,
            names,
            relative_level,
            type_only,
        });
    }

    fn collect_from_names(&mut self, node: Node<'_>, module: &str) -> Vec<(String, Vec<Site>)> {
        let mut names = Vec::new();
        let mut cursor = node.walk();
        for child in node.children_by_field_name("name", &mut cursor) {
            let (imported, alias) = import_name_and_alias(child, self.source);
            if imported.is_empty() {
                continue;
            }
            let qualified = if module.is_empty() {
                imported.clone()
            } else {
                format!("{module}.{imported}")
            };
            self.pending
                .aliases
                .entry(self.file.relative_path.clone())
                .or_default()
                .insert(alias, qualified);
            names.push((imported, self.import_sites(child)));
        }
        if names.is_empty() && has_wildcard_import(node) {
            names.push(("*".to_string(), Vec::new()));
        }
        names
    }

    // SCIP producers can cover the complete rename, the dotted name, its
    // final segment or the alias token. Never use approximate offsets.
    fn import_sites(&self, node: Node<'_>) -> Vec<Site> {
        let name = node.child_by_field_name("name").unwrap_or(node);
        let Some(site) = self.site(name.byte_range()) else {
            return Vec::new();
        };
        let mut sites = vec![site];
        let leaf = name
            .named_child_count()
            .checked_sub(1)
            .and_then(|i| name.named_child(i as u32));
        for part in [leaf, Some(node), node.child_by_field_name("alias")]
            .into_iter()
            .flatten()
        {
            let token = Site::new(&self.file.relative_path, part.byte_range());
            if !sites.contains(&token) {
                sites.push(token);
            }
        }
        sites
    }
}

fn has_wildcard_import(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "wildcard_import");
    found
}
