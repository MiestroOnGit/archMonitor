use crate::contracts::class_meta;
use crate::pending::{Pending, PendingBase, PendingCtor};
use crate::syntax::{
    base_names, find_base_clause, function_info, is_type_specifier, line_of, type_kind, type_name,
    type_token, FunctionInfo,
};
use archmonitor_plugin_api::{
    slash_path, LanguageFacts, LanguageId, PackageId, Site, SourceFile, TypeFact, TypeId, TypeKind,
};
use extract_common::c_family::{package_name_for_file, PendingInclude};
use extract_common::node_text;
use tree_sitter::{Node, Tree};

pub(crate) fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
    pending: &mut Pending,
) {
    let mut collector = FileCollector {
        file,
        source: &file.contents,
        package_id: PackageId::new(
            &LanguageId::cpp(),
            &package_name_for_file(&file.relative_path),
        ),
        facts,
        pending,
        type_stack: Vec::new(),
        namespace_stack: Vec::new(),
        function_depth: 0,
    };
    collector.walk(tree.root_node());
}

struct FileCollector<'a> {
    file: &'a SourceFile,
    source: &'a str,
    package_id: PackageId,
    facts: &'a mut LanguageFacts,
    pending: &'a mut Pending,
    type_stack: Vec<TypeFrame>,
    namespace_stack: Vec<String>,
    function_depth: u32,
}

struct TypeFrame {
    id: TypeId,
    name: String,
    qualified_name: String,
}

impl FileCollector<'_> {
    fn walk(&mut self, node: Node<'_>) {
        match node.kind() {
            "preproc_include" => {
                self.record_include(node);
            }
            "namespace_definition" => {
                self.collect_namespace(node);
            }
            "alias_declaration" | "type_definition" => {
                self.record_alias(node);
                self.walk_children(node);
            }
            kind if is_type_specifier(kind) => {
                self.collect_type(node);
            }
            "function_definition" => {
                self.collect_function(node);
            }
            _ => self.walk_children(node),
        }
    }

    fn walk_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
    }

    fn record_alias(&mut self, node: Node<'_>) {
        let Some(mut ty) = node.child_by_field_name("type") else {
            return;
        };
        let field = if ty.kind() == "type_descriptor" {
            // A function or pointer to an enum is not the enum itself.
            if ty.child_by_field_name("declarator").is_some() {
                return;
            }
            let Some(inner) = ty.child_by_field_name("type") else {
                return;
            };
            ty = inner;
            "name"
        } else {
            "declarator"
        };
        if !matches!(ty.kind(), "type_identifier" | "qualified_identifier") {
            return;
        }
        let site = |name: Node<'_>| Site::new(&self.file.relative_path, name.byte_range());
        let mut cursor = node.walk();
        for alias in node.children_by_field_name(field, &mut cursor) {
            if alias.kind() == "type_identifier" {
                self.pending
                    .aliases
                    .push((site(alias), site(type_token(ty))));
            }
        }
    }

    fn record_include(&mut self, node: Node<'_>) {
        let Some(path) = node.child_by_field_name("path") else {
            return;
        };
        self.pending.includes.push(PendingInclude::new(
            self.file,
            &self.package_id,
            line_of(node),
            path,
        ));
    }

    fn collect_namespace(&mut self, node: Node<'_>) {
        let name = namespace_name(node, self.source);
        if !name.is_empty() {
            self.namespace_stack.push(name);
        }
        self.walk_namespace_body(node);
        if node.child_by_field_name("name").is_some() {
            self.namespace_stack.pop();
        }
    }

    fn walk_namespace_body(&mut self, node: Node<'_>) {
        if let Some(body) = node.child_by_field_name("body") {
            self.walk_children(body);
        } else {
            self.walk_children(node);
        }
    }

    fn collect_type(&mut self, node: Node<'_>) {
        let kind = type_kind(node);
        let name = type_name(node, self.source);
        let body = node.child_by_field_name("body");
        if name.is_empty() || body.is_none() {
            self.walk_optional_body(body);
            return;
        }
        let frame = self.emit_type(node, &name, kind, body);
        let site = Site::new(&self.file.relative_path, type_token(node).byte_range());
        self.pending.declarations.insert(frame.id.clone(), site);
        self.record_bases(node, &frame.id);
        self.type_stack.push(frame);
        if let Some(body) = body {
            self.walk_class_body(body, &name);
        }
        self.type_stack.pop();
    }

    fn walk_optional_body(&mut self, body: Option<Node<'_>>) {
        if let Some(body) = body {
            self.walk_children(body);
        }
    }

    fn emit_type(
        &mut self,
        node: Node<'_>,
        name: &str,
        kind: TypeKind,
        body: Option<Node<'_>>,
    ) -> TypeFrame {
        let line = line_of(node);
        let qualified_name = self.qualify(name);
        let parent_type = self.type_stack.last().map(|frame| frame.id.clone());
        let nested_in_function = self.function_depth > 0;
        let is_nested = parent_type.is_some() || nested_in_function;
        let id = TypeId::new(
            &LanguageId::cpp(),
            &slash_path(&self.file.relative_path),
            &qualified_name,
            line,
        );
        let meta = body
            .map(|body| class_meta(body, name, self.source))
            .unwrap_or_default();
        let has_pure_virtual = meta.has_pure_virtual;
        self.facts.types.push(TypeFact {
            id: id.clone(),
            name: name.to_string(),
            qualified_name: qualified_name.clone(),
            package_id: self.package_id.clone(),
            file: self.file.relative_path.clone(),
            line,
            kind: recorded_kind(kind, has_pure_virtual),
            parent_type,
            is_contract: has_pure_virtual,
            is_concrete: !has_pure_virtual,
            is_nested,
            nested_in_function,
            is_static_nested: is_nested,
        });
        self.pending.class_meta.insert(id.clone(), meta);
        TypeFrame {
            id,
            name: name.to_string(),
            qualified_name,
        }
    }

    fn record_bases(&mut self, node: Node<'_>, id: &TypeId) {
        let Some(bases) = find_base_clause(node) else {
            return;
        };
        let line = line_of(node);
        let names = base_names(bases, self.source);
        let only_base = names.len() == 1;
        for (base, token) in names {
            self.pending.bases.push(PendingBase {
                only_base,
                implementor: id.clone(),
                site: Site::new(&self.file.relative_path, token.byte_range()),
                line,
                base,
            });
        }
    }

    fn walk_class_body(&mut self, body: Node<'_>, class_name: &str) {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            self.collect_class_child(child, class_name);
        }
    }

    fn collect_class_child(&mut self, child: Node<'_>, class_name: &str) {
        match child.kind() {
            kind if is_type_specifier(kind) => self.collect_type(child),
            "function_definition" | "declaration" | "field_declaration" => {
                self.inspect_member(child, class_name);
                self.walk_nested_types_only(child);
            }
            _ => self.walk(child),
        }
    }

    fn walk_nested_types_only(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.collect_nested_type_child(child);
        }
    }

    fn collect_nested_type_child(&mut self, child: Node<'_>) {
        if is_type_specifier(child.kind()) {
            self.collect_type(child);
        } else {
            self.walk_nested_types_only(child);
        }
    }

    fn inspect_member(&mut self, node: Node<'_>, class_name: &str) {
        let Some(info) = function_info(node, self.source) else {
            return;
        };
        if info.is_destructor {
            return;
        }
        if info.name == class_name && !info.has_return_type {
            self.record_member_constructor(node, class_name, info);
        }
    }

    fn record_member_constructor(&mut self, node: Node<'_>, class_name: &str, info: FunctionInfo) {
        self.pending.constructors.push(PendingCtor {
            owner: None,
            class_name: class_name.to_string(),
            qualified_class: self.current_qualified_class(class_name),
            file: self.file.relative_path.clone(),
            line: line_of(node),
            collaborators: info.collaborators,
            is_definition: node.kind() == "function_definition",
        });
    }

    fn current_qualified_class(&self, class_name: &str) -> String {
        self.type_stack
            .last()
            .map(|frame| frame.qualified_name.clone())
            .unwrap_or_else(|| class_name.to_string())
    }

    fn collect_function(&mut self, node: Node<'_>) {
        self.record_out_of_line_constructor(node);
        self.function_depth += 1;
        self.walk_optional_body(node.child_by_field_name("body"));
        self.function_depth -= 1;
    }

    fn record_out_of_line_constructor(&mut self, node: Node<'_>) {
        let Some(info) = function_info(node, self.source) else {
            return;
        };
        if !info.is_constructor_out_of_line {
            return;
        }
        self.pending.constructors.push(PendingCtor {
            owner: info
                .owner
                .map(|span| Site::new(&self.file.relative_path, span)),
            class_name: info.class_name.clone().unwrap_or(info.name.clone()),
            qualified_class: info
                .qualified_class
                .clone()
                .unwrap_or_else(|| info.name.clone()),
            file: self.file.relative_path.clone(),
            line: line_of(node),
            collaborators: info.collaborators,
            is_definition: true,
        });
    }

    fn qualify(&self, name: &str) -> String {
        let mut parts = self.namespace_stack.clone();
        for frame in &self.type_stack {
            parts.push(frame.name.clone());
        }
        parts.push(name.to_string());
        parts.join("::")
    }
}

fn namespace_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())
        .unwrap_or_default()
}

fn recorded_kind(kind: TypeKind, has_pure_virtual: bool) -> TypeKind {
    if has_pure_virtual && matches!(kind, TypeKind::Class | TypeKind::Struct) {
        TypeKind::AbstractClass
    } else {
        kind
    }
}
