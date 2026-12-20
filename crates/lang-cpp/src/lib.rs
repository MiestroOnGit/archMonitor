//! C++ language frontend.
//!
//! Packages are directories. Namespaces are recorded on qualified type names
//! and are not required. Abstract classes (pure virtual methods, including
//! inherited unimplemented contracts) are contracts. `base_class_clause`
//! entries become implementations. Constructors are injection sites.
//!
//! Include resolution matches the C frontend: relative first, then
//! `compile_commands.json` include paths, otherwise a unique project-header
//! suffix match. Macros are not expanded.

mod functions;
mod includes;

use crate::includes::{
    package_name_for_file, parse_include_path, resolve_includes, PendingInclude,
};
use archmonitor_plugin_api::{
    slash_path, ExtractContext, FrontendError, ImplementationFact, InjectionFact, InjectionSite,
    LanguageFacts, LanguageFrontend, LanguageId, PackageFact, PackageId, SourceFile, TypeFact,
    TypeId, TypeKind,
};
use extract_common::{node_text, run_frontend_pipeline, FrontendHooks, FunctionSyntax};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::{Language, Node, Tree};

pub struct CppFrontend;

impl LanguageFrontend for CppFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn file_extensions(&self) -> &[&str] {
        &["cc", "cpp", "cxx", "hpp", "hh", "hxx", "h"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&CppHooks::default(), cx, files)
    }
}

#[derive(Default)]
struct CppHooks {
    pending: RefCell<Pending>,
}

#[derive(Default)]
struct Pending {
    includes: Vec<PendingInclude>,
    bases: Vec<PendingBase>,
    constructors: Vec<PendingCtor>,
    class_meta: HashMap<TypeId, ClassMeta>,
}

struct PendingBase {
    implementor: TypeId,
    file: PathBuf,
    line: u32,
    base: String,
}

struct PendingCtor {
    class_name: String,
    qualified_class: String,
    file: PathBuf,
    line: u32,
    collaborators: Vec<String>,
    is_definition: bool,
}

#[derive(Default)]
struct ClassMeta {
    has_pure_virtual: bool,
    has_method_body: bool,
}

impl FrontendHooks for CppHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::cpp()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_cpp::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        let mut collector = FileCollector {
            file,
            source: &file.contents,
            package_id: PackageId::new(
                &LanguageId::cpp(),
                &package_name_for_file(&file.relative_path),
            ),
            facts,
            pending: &mut self.pending.borrow_mut(),
            type_stack: Vec::new(),
            namespace_stack: Vec::new(),
            function_depth: 0,
        };
        collector.walk(tree.root_node());
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.packages = build_directory_packages(LanguageId::cpp(), files);
        let pending = self.pending.borrow();
        resolve_includes(&LanguageId::cpp(), cx, files, &pending.includes, facts);
        finalize_abstract(&pending, facts);
        resolve_implementations(&pending, facts);
        resolve_constructors(&pending, facts);
        Ok(())
    }

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        Some(&functions::FUNCTION_SYNTAX)
    }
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
                return;
            }
            "namespace_definition" => {
                self.collect_namespace(node);
                return;
            }
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                self.collect_type(node);
                return;
            }
            "function_definition" => {
                self.collect_function(node);
                return;
            }
            _ => {}
        }
        self.walk_children(node);
    }

    fn walk_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
    }

    fn record_include(&mut self, node: Node<'_>) {
        let Some(path) = node.child_by_field_name("path") else {
            return;
        };
        let text = node_text(path, self.source);
        let (raw, angled) = parse_include_path(text).unwrap_or_else(|| (text.to_string(), false));
        self.pending.includes.push(PendingInclude {
            from_file: self.file.relative_path.clone(),
            from_package: self.package_id.clone(),
            line: line_of(node),
            raw,
            angled,
        });
    }

    fn collect_namespace(&mut self, node: Node<'_>) {
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(n, self.source).to_string())
            .unwrap_or_default();
        if !name.is_empty() {
            self.namespace_stack.push(name);
        }
        if let Some(body) = node.child_by_field_name("body") {
            self.walk_children(body);
        } else {
            self.walk_children(node);
        }
        if node.child_by_field_name("name").is_some() {
            self.namespace_stack.pop();
        }
    }

    fn collect_type(&mut self, node: Node<'_>) {
        let kind = match node.kind() {
            "struct_specifier" => TypeKind::Struct,
            "union_specifier" => TypeKind::Union,
            "enum_specifier" => TypeKind::Enum,
            _ => TypeKind::Class,
        };
        let name = node
            .child_by_field_name("name")
            .map(|n| simple_type_name(n, self.source))
            .unwrap_or_default();
        let body = node.child_by_field_name("body");
        if name.is_empty() || body.is_none() {
            if let Some(body) = body {
                self.walk_children(body);
            }
            return;
        }
        let line = line_of(node);
        let qualified_name = self.qualify(&name);
        let parent_type = self.type_stack.last().map(|frame| frame.id.clone());
        let nested_in_function = self.function_depth > 0;
        let is_nested = parent_type.is_some() || nested_in_function;
        let id = TypeId::new(
            &LanguageId::cpp(),
            &slash_path(&self.file.relative_path),
            &qualified_name,
            line,
        );
        let has_pure_virtual = body
            .map(|body| class_has_pure_virtual(body, self.source))
            .unwrap_or(false);
        self.facts.types.push(TypeFact {
            id: id.clone(),
            name: name.clone(),
            qualified_name: qualified_name.clone(),
            package_id: self.package_id.clone(),
            file: self.file.relative_path.clone(),
            line,
            kind: if has_pure_virtual && matches!(kind, TypeKind::Class | TypeKind::Struct) {
                TypeKind::AbstractClass
            } else {
                kind
            },
            parent_type,
            is_contract: has_pure_virtual,
            is_concrete: !has_pure_virtual,
            is_nested,
            nested_in_function,
            is_static_nested: is_nested,
        });
        self.pending.class_meta.insert(
            id.clone(),
            ClassMeta {
                has_pure_virtual,
                has_method_body: false,
            },
        );
        if let Some(bases) = find_base_clause(node) {
            for base in base_names(bases, self.source) {
                self.pending.bases.push(PendingBase {
                    implementor: id.clone(),
                    file: self.file.relative_path.clone(),
                    line,
                    base,
                });
            }
        }

        self.type_stack.push(TypeFrame {
            id: id.clone(),
            name: name.clone(),
            qualified_name,
        });
        if let Some(body) = body {
            self.walk_class_body(body, &name);
        }
        self.type_stack.pop();
    }

    fn walk_class_body(&mut self, body: Node<'_>, class_name: &str) {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            match child.kind() {
                "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                    self.collect_type(child);
                }
                "function_definition" | "declaration" | "field_declaration" => {
                    self.inspect_member(child, class_name);
                    self.walk_nested_types_only(child);
                }
                "template_declaration" => self.walk(child),
                _ => self.walk(child),
            }
        }
    }

    fn walk_nested_types_only(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier" => {
                    self.collect_type(child);
                }
                _ => self.walk_nested_types_only(child),
            }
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
            self.pending.constructors.push(PendingCtor {
                class_name: class_name.to_string(),
                qualified_class: self
                    .type_stack
                    .last()
                    .map(|frame| frame.qualified_name.clone())
                    .unwrap_or_else(|| class_name.to_string()),
                file: self.file.relative_path.clone(),
                line: line_of(node),
                collaborators: info.collaborators,
                is_definition: node.kind() == "function_definition",
            });
            return;
        }
        if node.kind() == "function_definition" && !info.pure_virtual {
            if let Some(frame) = self.type_stack.last() {
                if let Some(meta) = self.pending.class_meta.get_mut(&frame.id) {
                    meta.has_method_body = true;
                }
            }
        }
    }

    fn collect_function(&mut self, node: Node<'_>) {
        if let Some(info) = function_info(node, self.source) {
            if info.is_constructor_out_of_line {
                self.pending.constructors.push(PendingCtor {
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
        }
        self.function_depth += 1;
        if let Some(body) = node.child_by_field_name("body") {
            self.walk_children(body);
        }
        self.function_depth -= 1;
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

struct FunctionInfo {
    name: String,
    class_name: Option<String>,
    qualified_class: Option<String>,
    collaborators: Vec<String>,
    has_return_type: bool,
    is_destructor: bool,
    is_constructor_out_of_line: bool,
    pure_virtual: bool,
}

fn function_info(node: Node<'_>, source: &str) -> Option<FunctionInfo> {
    let declarator = find_function_declarator(node)?;
    let name_node = declarator.child_by_field_name("declarator")?;
    let raw_name = declarator_name(name_node, source);
    let is_destructor = raw_name.contains('~') || name_node.kind() == "destructor_name";
    let (class_name, qualified_class, simple) = split_function_name(&raw_name);
    let is_constructor_out_of_line = class_name
        .as_ref()
        .map(|class| class == &simple)
        .unwrap_or(false);
    let params = declarator
        .child_by_field_name("parameters")
        .map(|list| parameter_names(list, source))
        .unwrap_or_default();
    Some(FunctionInfo {
        name: simple,
        class_name,
        qualified_class,
        collaborators: params,
        has_return_type: node.child_by_field_name("type").is_some(),
        is_destructor,
        is_constructor_out_of_line,
        pure_virtual: is_pure_virtual_member(node, source),
    })
}

fn find_function_declarator(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "function_declarator" {
        return Some(node);
    }
    if let Some(declarator) = node.child_by_field_name("declarator") {
        if let Some(found) = find_function_declarator(declarator) {
            return Some(found);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_function_declarator(child) {
            return Some(found);
        }
    }
    None
}

fn declarator_name(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "field_identifier" | "type_identifier" | "destructor_name" => {
            node_text(node, source).to_string()
        }
        "qualified_identifier" => node_text(node, source).replace(' ', ""),
        _ => {
            if let Some(inner) = node.child_by_field_name("declarator") {
                return declarator_name(inner, source);
            }
            if let Some(name) = node.child_by_field_name("name") {
                return declarator_name(name, source);
            }
            node_text(node, source).to_string()
        }
    }
}

fn split_function_name(raw: &str) -> (Option<String>, Option<String>, String) {
    let cleaned = raw.trim();
    if let Some((scope, name)) = cleaned.rsplit_once("::") {
        let class = scope.rsplit("::").next().unwrap_or(scope).to_string();
        (
            Some(class),
            Some(scope.to_string()),
            name.trim_start_matches('~').to_string(),
        )
    } else {
        (None, None, cleaned.trim_start_matches('~').to_string())
    }
}

fn parameter_names(list: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = list.walk();
    for child in list.named_children(&mut cursor) {
        if !matches!(
            child.kind(),
            "parameter_declaration"
                | "optional_parameter_declaration"
                | "variadic_parameter_declaration"
        ) {
            continue;
        }
        let type_text = child
            .child_by_field_name("type")
            .map(|n| node_text(n, source).trim().to_string())
            .unwrap_or_default();
        if type_text == "void" && child.child_by_field_name("declarator").is_none() {
            continue;
        }
        if let Some(declarator) = child.child_by_field_name("declarator") {
            let name = declarator_name(declarator, source);
            if !name.is_empty() {
                names.push(name);
                continue;
            }
        }
        if !type_text.is_empty() {
            names.push(type_text);
        } else {
            names.push(node_text(child, source).to_string());
        }
    }
    names
}

fn is_pure_virtual_member(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "pure_virtual_clause" {
            return true;
        }
    }
    if find_function_declarator(node).is_none() {
        return false;
    }
    let mut cursor = node.walk();
    for child in node.children_by_field_name("default_value", &mut cursor) {
        if node_text(child, source).trim() == "0" {
            return true;
        }
    }
    false
}

fn class_has_pure_virtual(body: Node<'_>, source: &str) -> bool {
    fn walk(node: Node<'_>, source: &str) -> bool {
        if matches!(
            node.kind(),
            "class_specifier" | "struct_specifier" | "union_specifier"
        ) {
            return false;
        }
        if matches!(
            node.kind(),
            "function_definition" | "declaration" | "field_declaration"
        ) && is_pure_virtual_member(node, source)
        {
            return true;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if walk(child, source) {
                return true;
            }
        }
        false
    }
    walk(body, source)
}

fn find_base_clause(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "base_class_clause" {
            return Some(child);
        }
    }
    None
}

fn base_names(clause: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = clause.walk();
    for child in clause.named_children(&mut cursor) {
        if child.kind() == "access_specifier" || child.kind() == "virtual" {
            continue;
        }
        let name = simple_type_name(child, source);
        if !name.is_empty()
            && name != "public"
            && name != "private"
            && name != "protected"
            && name != "virtual"
        {
            names.push(name);
        }
    }
    names
}

fn simple_type_name(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "type_identifier" | "identifier" | "namespace_identifier" => {
            node_text(node, source).to_string()
        }
        "qualified_identifier" => node_text(node, source).replace(' ', ""),
        "template_type" => node
            .child_by_field_name("name")
            .map(|n| simple_type_name(n, source))
            .unwrap_or_else(|| {
                node_text(node, source)
                    .split('<')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            }),
        _ => {
            let text = node_text(node, source).replace(' ', "");
            text.split('<').next().unwrap_or(&text).to_string()
        }
    }
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

fn finalize_abstract(pending: &Pending, facts: &mut LanguageFacts) {
    let mut changed = true;
    while changed {
        changed = false;
        let snapshot: HashMap<TypeId, bool> = facts
            .types
            .iter()
            .map(|ty| (ty.id.clone(), ty.is_contract))
            .collect();
        let mut updates = Vec::new();
        for ty in &facts.types {
            if !matches!(
                ty.kind,
                TypeKind::Class | TypeKind::Struct | TypeKind::AbstractClass
            ) {
                continue;
            }
            let meta = pending.class_meta.get(&ty.id);
            let direct = meta.map(|m| m.has_pure_virtual).unwrap_or(ty.is_contract);
            let inherits_abstract = pending.bases.iter().any(|base| {
                base.implementor == ty.id
                    && lookup_type(facts, &base.file, &base.base)
                        .and_then(|id| snapshot.get(&id).copied())
                        .unwrap_or(false)
            });
            let unimplemented = meta.map(|m| !m.has_method_body).unwrap_or(false);
            let is_contract = direct || (inherits_abstract && unimplemented);
            updates.push((ty.id.clone(), is_contract));
        }
        for (id, is_contract) in updates {
            if let Some(ty) = facts.types.iter_mut().find(|ty| ty.id == id) {
                if ty.is_contract != is_contract {
                    changed = true;
                }
                ty.is_contract = is_contract;
                ty.is_concrete = !is_contract;
                if is_contract {
                    ty.kind = TypeKind::AbstractClass;
                }
            }
        }
    }
}

fn resolve_implementations(pending: &Pending, facts: &mut LanguageFacts) {
    let concrete: HashSet<TypeId> = facts
        .types
        .iter()
        .filter(|ty| ty.is_concrete)
        .map(|ty| ty.id.clone())
        .collect();
    for base in &pending.bases {
        if !concrete.contains(&base.implementor) {
            continue;
        }
        if let Some(contract) = lookup_type(facts, &base.file, &base.base) {
            if contract != base.implementor {
                facts.implementations.push(ImplementationFact {
                    implementor: base.implementor.clone(),
                    contract,
                    file: base.file.clone(),
                    line: base.line,
                });
            }
        }
    }
}

fn resolve_constructors(pending: &Pending, facts: &mut LanguageFacts) {
    let mut chosen: HashMap<TypeId, Vec<&PendingCtor>> = HashMap::new();
    for ctor in &pending.constructors {
        if let Some(type_id) = lookup_type(facts, &ctor.file, &ctor.qualified_class)
            .or_else(|| lookup_type(facts, &ctor.file, &ctor.class_name))
        {
            chosen.entry(type_id).or_default().push(ctor);
        }
    }
    for (type_id, ctors) in chosen {
        let has_definition = ctors.iter().any(|ctor| ctor.is_definition);
        for ctor in ctors {
            if has_definition && !ctor.is_definition {
                continue;
            }
            facts.injections.push(InjectionFact {
                type_id: type_id.clone(),
                site: InjectionSite::Constructor,
                collaborator_count: ctor.collaborators.len() as u32,
                collaborators: ctor.collaborators.clone(),
                file: ctor.file.clone(),
                line: ctor.line,
            });
        }
    }
}

fn lookup_type(facts: &LanguageFacts, file: &Path, name: &str) -> Option<TypeId> {
    let simple = name.rsplit("::").next().unwrap_or(name);
    let mut candidates: Vec<&TypeFact> = facts
        .types
        .iter()
        .filter(|ty| ty.qualified_name == name || ty.name == simple)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if let Some(same) = candidates
        .iter()
        .find(|ty| ty.file == file && (ty.qualified_name == name || ty.name == simple))
    {
        return Some(same.id.clone());
    }
    if let Some(edge) = facts.edges.iter().find(|edge| {
        edge.from_file == file
            && edge
                .to_file
                .as_ref()
                .map(|path| candidates.iter().any(|ty| ty.file == *path))
                .unwrap_or(false)
    }) {
        if let Some(path) = &edge.to_file {
            if let Some(ty) = candidates.iter().find(|ty| ty.file == *path) {
                return Some(ty.id.clone());
            }
        }
    }
    if candidates.len() == 1 {
        return Some(candidates.remove(0).id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}

fn build_directory_packages(language: LanguageId, files: &[SourceFile]) -> Vec<PackageFact> {
    let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
    for file in files {
        let mut dir = file
            .relative_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        if dir.as_os_str().is_empty() {
            dir = PathBuf::from(".");
        }
        loop {
            let name = if dir == Path::new(".") {
                ".".to_string()
            } else {
                slash_path(&dir)
            };
            packages.entry(name.clone()).or_insert_with(|| PackageFact {
                id: PackageId::new(&language, &name),
                name: name.clone(),
                language: language.clone(),
                path: dir.clone(),
                parent: parent_package_id(&language, &dir),
                files: Vec::new(),
            });
            if dir == Path::new(".") {
                break;
            }
            dir = dir
                .parent()
                .map(Path::to_path_buf)
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| PathBuf::from("."));
        }
        let name = package_name_for_file(&file.relative_path);
        if let Some(package) = packages.get_mut(&name) {
            package.files.push(file.relative_path.clone());
        }
    }
    packages.into_values().collect()
}

fn parent_package_id(language: &LanguageId, dir: &Path) -> Option<PackageId> {
    if dir == Path::new(".") {
        return None;
    }
    let parent = dir.parent().filter(|parent| !parent.as_os_str().is_empty());
    match parent {
        Some(parent) => Some(PackageId::new(language, &slash_path(parent))),
        None => Some(PackageId::new(language, ".")),
    }
}
