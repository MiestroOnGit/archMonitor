//! C language frontend.
//!
//! Packages are directories. Facts cover `#include` edges and nested
//! structs/unions. C has no interface or injection facts.
//!
//! Include resolution: relative to the including file first; then
//! `compile_commands.json` include paths when that file exists; otherwise a
//! unique project-header suffix match. Unresolved includes stay unresolved.
//! Macros are not expanded.

mod functions;
mod includes;

use crate::includes::{
    package_name_for_file, parse_include_path, resolve_includes, PendingInclude,
};
use archmonitor_plugin_api::{
    slash_path, ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId,
    PackageFact, PackageId, SourceFile, TypeFact, TypeId, TypeKind,
};
use extract_common::{node_text, run_frontend_pipeline, FrontendHooks, FunctionSyntax};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tree_sitter::{Language, Node, Tree};

pub struct CFrontend;

impl LanguageFrontend for CFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::c()
    }

    fn file_extensions(&self) -> &[&str] {
        &["c", "h"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&CHooks::default(), cx, files)
    }
}

#[derive(Default)]
struct CHooks {
    pending: RefCell<Vec<PendingInclude>>,
}

impl FrontendHooks for CHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::c()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_c::LANGUAGE.into()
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
                &LanguageId::c(),
                &package_name_for_file(&file.relative_path),
            ),
            facts,
            includes: &mut self.pending.borrow_mut(),
            type_stack: Vec::new(),
            function_depth: 0,
            recorded: Vec::new(),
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
        facts.packages = build_directory_packages(LanguageId::c(), files);
        resolve_includes(&LanguageId::c(), cx, files, &self.pending.borrow(), facts);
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
                return;
            }
            "struct_specifier" | "union_specifier" | "enum_specifier" => {
                self.collect_specifier(node);
                return;
            }
            "type_definition" => {
                self.collect_typedef(node);
                return;
            }
            "function_definition" => {
                self.function_depth += 1;
                self.walk_children(node);
                self.function_depth -= 1;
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
            self.includes.push(PendingInclude {
                from_file: self.file.relative_path.clone(),
                from_package: self.package_id.clone(),
                line: line_of(node),
                raw: node_text(node, self.source).to_string(),
                angled: false,
            });
            return;
        };
        let text = node_text(path, self.source);
        let (raw, angled) = parse_include_path(text).unwrap_or_else(|| (text.to_string(), false));
        self.includes.push(PendingInclude {
            from_file: self.file.relative_path.clone(),
            from_package: self.package_id.clone(),
            line: line_of(node),
            raw,
            angled,
        });
    }

    fn collect_specifier(&mut self, node: Node<'_>) {
        let kind = match node.kind() {
            "union_specifier" => TypeKind::Union,
            "enum_specifier" => TypeKind::Enum,
            _ => TypeKind::Struct,
        };
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(n, self.source).to_string())
            .unwrap_or_default();
        let body = node.child_by_field_name("body");
        if !name.is_empty() && body.is_some() {
            self.emit_type(&name, kind, line_of(node));
            let id = self.facts.types.last().map(|ty| ty.id.clone());
            let qualified = self
                .facts
                .types
                .last()
                .map(|ty| ty.qualified_name.clone())
                .unwrap_or_else(|| name.clone());
            if let Some(id) = id {
                self.type_stack.push(TypeFrame {
                    id,
                    qualified_name: qualified,
                });
                if let Some(body) = body {
                    self.walk_children(body);
                }
                self.type_stack.pop();
                return;
            }
        }
        if let Some(body) = body {
            self.walk_children(body);
        }
    }

    fn collect_typedef(&mut self, node: Node<'_>) {
        let Some(type_node) = node.child_by_field_name("type") else {
            self.walk_children(node);
            return;
        };
        if matches!(
            type_node.kind(),
            "struct_specifier" | "union_specifier" | "enum_specifier"
        ) {
            let named = type_node.child_by_field_name("name").is_some();
            if named {
                self.collect_specifier(type_node);
            } else if let Some(decl) = first_typedef_name(node, self.source) {
                let kind = match type_node.kind() {
                    "union_specifier" => TypeKind::Union,
                    "enum_specifier" => TypeKind::Enum,
                    _ => TypeKind::Struct,
                };
                self.emit_type(&decl, kind, line_of(node));
                if let Some(body) = type_node.child_by_field_name("body") {
                    if let Some(ty) = self.facts.types.last() {
                        self.type_stack.push(TypeFrame {
                            id: ty.id.clone(),
                            qualified_name: ty.qualified_name.clone(),
                        });
                        self.walk_children(body);
                        self.type_stack.pop();
                    } else {
                        self.walk_children(body);
                    }
                }
            }
            return;
        }
        self.walk_children(node);
    }

    fn emit_type(&mut self, name: &str, kind: TypeKind, line: u32) {
        if self
            .recorded
            .iter()
            .any(|(recorded, recorded_line)| recorded == name && *recorded_line == line)
        {
            return;
        }
        self.recorded.push((name.to_string(), line));
        let qualified_name = match self.type_stack.last() {
            Some(parent) => format!("{}.{}", parent.qualified_name, name),
            None => name.to_string(),
        };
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
        _ => {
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
    }
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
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
