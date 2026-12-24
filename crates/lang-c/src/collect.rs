use archmonitor_plugin_api::{
    slash_path, LanguageFacts, LanguageId, PackageId, SourceFile, TypeFact, TypeId, TypeKind,
};
use extract_common::c_family::{package_name_for_file, parse_include_path, PendingInclude};
use extract_common::node_text;
use tree_sitter::{Node, Tree};

pub(crate) fn collect_file(
    file: &SourceFile,
    tree: &Tree,
    facts: &mut LanguageFacts,
    includes: &mut Vec<PendingInclude>,
) {
    let mut collector = FileCollector {
        file,
        source: &file.contents,
        package_id: PackageId::new(
            &LanguageId::c(),
            &package_name_for_file(&file.relative_path),
        ),
        facts,
        includes,
        type_stack: Vec::new(),
        function_depth: 0,
        recorded: Vec::new(),
    };
    collector.walk(tree.root_node());
}

struct FileCollector<'a> {
    file: &'a SourceFile,
    source: &'a str,
    package_id: PackageId,
    facts: &'a mut LanguageFacts,
    includes: &'a mut Vec<PendingInclude>,
    type_stack: Vec<TypeFrame>,
    function_depth: u32,
    recorded: Vec<(String, u32)>,
}

struct TypeFrame {
    id: TypeId,
    qualified_name: String,
}

impl FileCollector<'_> {
    fn walk(&mut self, node: Node<'_>) {
        match node.kind() {
            "preproc_include" => {
                self.record_include(node);
            }
            "struct_specifier" | "union_specifier" | "enum_specifier" => {
                self.collect_specifier(node);
            }
            "type_definition" => {
                self.collect_typedef(node);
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

    fn record_include(&mut self, node: Node<'_>) {
        self.includes.push(pending_include(
            self.file,
            &self.package_id,
            node,
            self.source,
        ));
    }

    fn collect_function(&mut self, node: Node<'_>) {
        self.function_depth += 1;
        self.walk_children(node);
        self.function_depth -= 1;
    }

    fn collect_specifier(&mut self, node: Node<'_>) {
        let kind = specifier_kind(node);
        let name = specifier_name(node, self.source);
        let body = node.child_by_field_name("body");
        if name.is_empty() || body.is_none() {
            self.walk_optional_body(body);
            return;
        }
        self.emit_type(&name, kind, line_of(node));
        self.enter_recorded_type(body);
    }

    fn enter_recorded_type(&mut self, body: Option<Node<'_>>) {
        let Some(frame) = last_type_frame(self.facts) else {
            self.walk_optional_body(body);
            return;
        };
        self.type_stack.push(frame);
        self.walk_optional_body(body);
        self.type_stack.pop();
    }

    fn walk_optional_body(&mut self, body: Option<Node<'_>>) {
        if let Some(body) = body {
            self.walk_children(body);
        }
    }

    fn collect_typedef(&mut self, node: Node<'_>) {
        let Some(type_node) = node.child_by_field_name("type") else {
            self.walk_children(node);
            return;
        };
        if !is_aggregate_specifier(type_node) {
            self.walk_children(node);
            return;
        }
        if type_node.child_by_field_name("name").is_some() {
            self.collect_specifier(type_node);
            return;
        }
        self.collect_anonymous_typedef(node, type_node);
    }

    fn collect_anonymous_typedef(&mut self, node: Node<'_>, type_node: Node<'_>) {
        let Some(decl) = first_typedef_name(node, self.source) else {
            return;
        };
        self.emit_type(&decl, specifier_kind(type_node), line_of(node));
        self.enter_recorded_type(type_node.child_by_field_name("body"));
    }

    fn emit_type(&mut self, name: &str, kind: TypeKind, line: u32) {
        if already_recorded(&self.recorded, name, line) {
            return;
        }
        self.recorded.push((name.to_string(), line));
        let qualified_name = qualify_name(&self.type_stack, name);
        let parent_type = self.type_stack.last().map(|frame| frame.id.clone());
        let nested_in_function = self.function_depth > 0;
        let is_nested = parent_type.is_some() || nested_in_function;
        let id = TypeId::new(
            &LanguageId::c(),
            &slash_path(&self.file.relative_path),
            &qualified_name,
            line,
        );
        self.facts.types.push(TypeFact {
            id,
            name: name.to_string(),
            qualified_name,
            package_id: self.package_id.clone(),
            file: self.file.relative_path.clone(),
            line,
            kind,
            parent_type,
            is_contract: false,
            is_concrete: true,
            is_nested,
            nested_in_function,
            is_static_nested: is_nested,
        });
    }
}

fn pending_include(
    file: &SourceFile,
    package_id: &PackageId,
    node: Node<'_>,
    source: &str,
) -> PendingInclude {
    let (raw, angled) = include_path_text(node, source);
    PendingInclude {
        from_file: file.relative_path.clone(),
        from_package: package_id.clone(),
        line: line_of(node),
        raw,
        angled,
    }
}

fn include_path_text(node: Node<'_>, source: &str) -> (String, bool) {
    let Some(path) = node.child_by_field_name("path") else {
        return (node_text(node, source).to_string(), false);
    };
    let text = node_text(path, source);
    parse_include_path(text).unwrap_or_else(|| (text.to_string(), false))
}

fn specifier_kind(node: Node<'_>) -> TypeKind {
    match node.kind() {
        "union_specifier" => TypeKind::Union,
        "enum_specifier" => TypeKind::Enum,
        _ => TypeKind::Struct,
    }
}

fn specifier_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|n| node_text(n, source).to_string())
        .unwrap_or_default()
}

fn is_aggregate_specifier(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "struct_specifier" | "union_specifier" | "enum_specifier"
    )
}

fn last_type_frame(facts: &LanguageFacts) -> Option<TypeFrame> {
    facts.types.last().map(|ty| TypeFrame {
        id: ty.id.clone(),
        qualified_name: ty.qualified_name.clone(),
    })
}

fn already_recorded(recorded: &[(String, u32)], name: &str, line: u32) -> bool {
    recorded
        .iter()
        .any(|(recorded, recorded_line)| recorded == name && *recorded_line == line)
}

fn qualify_name(type_stack: &[TypeFrame], name: &str) -> String {
    match type_stack.last() {
        Some(parent) => format!("{}.{}", parent.qualified_name, name),
        None => name.to_string(),
    }
}

fn first_typedef_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.children_by_field_name("declarator", &mut cursor) {
        if let Some(name) = declarator_name(child, source) {
            return Some(name);
        }
    }
    None
}

fn declarator_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "type_identifier" | "identifier" => Some(node_text(node, source).to_string()),
        _ => nested_declarator_name(node, source),
    }
}

fn nested_declarator_name(node: Node<'_>, source: &str) -> Option<String> {
    if let Some(inner) = node.child_by_field_name("declarator") {
        return declarator_name(inner, source);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(name) = declarator_name(child, source) {
            return Some(name);
        }
    }
    None
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}
