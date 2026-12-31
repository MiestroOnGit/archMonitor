pub(crate) mod injections;
mod registrations;
mod type_checking;

use crate::packages::package_id_for_file;
use crate::pending::{ClassMeta, Pending, PendingBase, PendingImport};
use crate::syntax::{
    attribute_names, collect_bases, decorator_names, definition_node, function_name,
    import_name_and_alias, is_contract_base, is_property_decorator, is_protocol_base, line_of,
    parse_from_module, Base,
};
use archmonitor_plugin_api::{
    slash_path, LanguageFacts, LanguageId, PackageId, Site, SourceFile, SourceLinks, TypeFact,
    TypeId, TypeKind,
};
use extract_common::{node_text, walk_named};
use std::collections::HashMap;
use tree_sitter::{Node, Tree};

pub(crate) fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
    pending: &mut Pending,
    links: Option<&dyn SourceLinks>,
) {
    let package_id = package_id_for_file(&file.relative_path);
    let mut collector = FileCollector {
        file,
        source: &file.contents,
        package_id,
        facts,
        pending,
        links,
        type_stack: Vec::new(),
        function_depth: 0,
    };
    collector.collect_imports(tree.root_node());
    collector.walk(tree.root_node());
}

struct FileCollector<'a> {
    file: &'a SourceFile,
    source: &'a str,
    package_id: PackageId,
    facts: &'a mut LanguageFacts,
    pending: &'a mut Pending,
    links: Option<&'a dyn SourceLinks>,
    type_stack: Vec<TypeFrame>,
    function_depth: u32,
}

#[derive(Clone)]
struct TypeFrame {
    id: TypeId,
    qualified_name: String,
}

impl FileCollector<'_> {
    fn site(&self, bytes: std::ops::Range<usize>) -> Option<Site> {
        self.links
            .is_some()
            .then(|| Site::new(&self.file.relative_path, bytes))
    }

    fn collect_imports(&mut self, root: Node<'_>) {
        walk_named(root, &mut |node| match node.kind() {
            "import_statement" => self.record_import_statement(node),
            "import_from_statement" => self.record_import_from(node),
            "future_import_statement" => {}
            _ => {}
        });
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
            let name = child.child_by_field_name("name").unwrap_or(child);
            self.pending.imports.push(PendingImport {
                from_file: self.file.relative_path.clone(),
                site: self.site(name.byte_range()),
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
            site: self.site(module_node.byte_range()),
            from_package: self.package_id.clone(),
            line: line_of(node),
            module,
            names,
            relative_level,
            type_only,
        });
    }

    fn collect_from_names(&mut self, node: Node<'_>, module: &str) -> Vec<(String, Option<Site>)> {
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
            let token = child.child_by_field_name("name").unwrap_or(child);
            names.push((imported, self.site(token.byte_range())));
        }
        if names.is_empty() && has_wildcard_import(node) {
            names.push(("*".to_string(), None));
        }
        names
    }

    fn walk(&mut self, node: Node<'_>) {
        match node.kind() {
            "class_definition" => {
                self.collect_class(node);
                return;
            }
            "function_definition" => {
                self.collect_function(node);
                return;
            }
            "call" => self.record_registration(node),
            _ => {}
        }
        self.walk_children(node);
    }

    fn collect_class(&mut self, node: Node<'_>) {
        let Some(name_node) = node.child_by_field_name("name") else {
            self.walk_children(node);
            return;
        };
        let name = node_text(name_node, self.source).to_string();
        if name.is_empty() {
            self.walk_children(node);
            return;
        }
        let identity = self.class_identity(&name, line_of(node));
        let site = self.site(name_node.byte_range());
        if let Some(site) = &site {
            self.pending
                .declarations
                .push((site.clone(), identity.id.clone()));
        }
        let flags = self.class_flags(node);
        self.push_class_type(&identity, &flags);
        self.record_class_bases(&identity, &flags.bases);
        self.record_registering_decorators(node, &identity);
        self.emit_dataclass_injection(node, &identity);
        self.record_data_type(node, &name, &flags.bases, site);
        self.type_stack.push(TypeFrame {
            id: identity.id.clone(),
            qualified_name: identity.qualified_name.clone(),
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.walk_class_body(body);
        }
        self.type_stack.pop();
    }

    fn class_identity(&self, name: &str, line: u32) -> ClassIdentity {
        let qualified_name = match self.type_stack.last() {
            Some(parent) => format!("{}.{}", parent.qualified_name, name),
            None => name.to_string(),
        };
        let id = TypeId::new(
            &LanguageId::python(),
            &slash_path(&self.file.relative_path),
            &qualified_name,
            line,
        );
        let parent_type = self.type_stack.last().map(|frame| frame.id.clone());
        let nested_in_function = self.function_depth > 0;
        ClassIdentity {
            id,
            name: name.to_string(),
            qualified_name,
            line,
            parent_type,
            nested_in_function,
            is_nested: nested_in_function || self.type_stack.last().is_some(),
        }
    }

    fn class_flags(&self, node: Node<'_>) -> ClassFlags {
        let mut bases = Vec::new();
        let mut metaclass_contract = false;
        if let Some(supers) = node.child_by_field_name("superclasses") {
            collect_bases(supers, self.source, &mut bases, &mut metaclass_contract);
        }
        let aliases = self.file_aliases();
        let protocol = bases
            .iter()
            .any(|base| is_protocol_base(&base.name, &aliases));
        let direct_contract = metaclass_contract
            || protocol
            || bases
                .iter()
                .any(|base| is_contract_base(&base.name, &aliases));
        ClassFlags {
            bases,
            protocol,
            direct_contract,
        }
    }

    fn file_aliases(&self) -> HashMap<String, String> {
        self.pending
            .aliases
            .get(&self.file.relative_path)
            .cloned()
            .unwrap_or_default()
    }

    fn push_class_type(&mut self, identity: &ClassIdentity, flags: &ClassFlags) {
        self.facts.types.push(TypeFact {
            id: identity.id.clone(),
            name: identity.name.clone(),
            qualified_name: identity.qualified_name.clone(),
            package_id: self.package_id.clone(),
            file: self.file.relative_path.clone(),
            line: identity.line,
            kind: class_kind(flags.protocol, flags.direct_contract),
            parent_type: identity.parent_type.clone(),
            is_contract: flags.direct_contract,
            is_concrete: !flags.direct_contract,
            is_nested: identity.is_nested,
            nested_in_function: identity.nested_in_function,
            is_static_nested: false,
        });
        self.pending.class_meta.insert(
            identity.id.clone(),
            ClassMeta {
                direct_contract: flags.direct_contract,
                protocol: flags.protocol,
                ..ClassMeta::default()
            },
        );
    }

    fn record_class_bases(&mut self, identity: &ClassIdentity, bases: &[Base]) {
        for base in bases {
            self.pending.bases.push(PendingBase {
                implementor: identity.id.clone(),
                file: self.file.relative_path.clone(),
                line: identity.line,
                base: base.name.clone(),
                site: base.token.clone().and_then(|bytes| self.site(bytes)),
            });
        }
    }

    fn walk_class_body(&mut self, body: Node<'_>) {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            self.collect_class_member(child);
            self.walk(child);
        }
    }

    fn collect_class_member(&mut self, child: Node<'_>) {
        let def = definition_node(child);
        let Some(frame) = self.type_stack.last().cloned() else {
            return;
        };
        match def.kind() {
            "function_definition" => self.record_method(&frame, child, def),
            "expression_statement" => self.record_attribute(&frame, def),
            _ => {}
        }
    }

    fn record_attribute(&mut self, frame: &TypeFrame, statement: Node<'_>) {
        if let Some(meta) = self.pending.class_meta.get_mut(&frame.id) {
            let names = attribute_names(statement, self.source);
            meta.defined_names.extend(names);
        }
    }

    fn record_method(&mut self, frame: &TypeFrame, child: Node<'_>, def: Node<'_>) {
        if let Some(meta) = self.pending.class_meta.get_mut(&frame.id) {
            let name = function_name(def, self.source);
            let decorators = decorator_names(child, self.source);
            if !decorators.iter().any(|name| is_property_decorator(name)) {
                meta.methods.insert(name.clone());
            }
            if decorators.iter().any(|name| name.contains("abstract")) {
                meta.abstract_names.insert(name);
                meta.direct_contract = true;
            } else {
                meta.defined_names.insert(name);
            }
        }
        if function_name(def, self.source) == "__init__" && self.function_depth == 0 {
            self.emit_init_injection(def, frame.id.clone());
        }
    }

    fn collect_function(&mut self, node: Node<'_>) {
        self.function_depth += 1;
        if let Some(body) = node.child_by_field_name("body") {
            self.walk(body);
        }
        self.function_depth -= 1;
    }

    fn walk_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
    }
}

struct ClassIdentity {
    id: TypeId,
    name: String,
    qualified_name: String,
    line: u32,
    parent_type: Option<TypeId>,
    nested_in_function: bool,
    is_nested: bool,
}

struct ClassFlags {
    bases: Vec<Base>,
    protocol: bool,
    direct_contract: bool,
}

fn class_kind(protocol: bool, direct_contract: bool) -> TypeKind {
    if protocol {
        TypeKind::Interface
    } else if direct_contract {
        TypeKind::AbstractClass
    } else {
        TypeKind::Class
    }
}

fn has_wildcard_import(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == "wildcard_import");
    found
}
