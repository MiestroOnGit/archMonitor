//! Python language frontend.
//!
//! Packages are directories (and the modules they contain). Contracts are
//! detected structurally: a class is a contract when it inherits `ABC` or
//! `Protocol`, uses `metaclass=ABCMeta`, declares `@abstractmethod`, or
//! inherits a project contract without defining methods of its own.
//!
//! Limits of structural `ABC`/`Protocol` detection:
//! - Dynamic bases (`class C(factory()):`) are not treated as contracts.
//! - `ABC`/`Protocol` imported under an alias is recognized only when the
//!   import is visible in the same file.
//! - `ABC.register` virtual subclasses are not implementations.
//! - Protocol structural subtyping without an explicit base is not recorded.
//! - `importlib` and other runtime imports stay unresolved.

mod functions;

use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, FrontendError, ImplementationFact, InjectionFact,
    InjectionSite, LanguageFacts, LanguageFrontend, LanguageId, PackageFact, PackageId, SourceFile,
    TypeFact, TypeId, TypeKind, UnresolvedDependency,
};
use extract_common::{node_text, run_frontend_pipeline, walk_named, FrontendHooks, FunctionSyntax};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::{Language, Node, Tree};

pub struct PythonFrontend;

impl LanguageFrontend for PythonFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::python()
    }

    fn file_extensions(&self) -> &[&str] {
        &["py"]
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        run_frontend_pipeline(&PythonHooks::default(), cx, files)
    }
}

#[derive(Default)]
struct PythonHooks {
    pending: RefCell<Pending>,
}

#[derive(Default)]
struct Pending {
    imports: Vec<PendingImport>,
    bases: Vec<PendingBase>,
    aliases: HashMap<PathBuf, HashMap<String, String>>,
    class_meta: HashMap<TypeId, ClassMeta>,
}

struct PendingImport {
    from_file: PathBuf,
    from_package: PackageId,
    line: u32,
    module: String,
    names: Vec<String>,
    relative_level: usize,
    from_import: bool,
}

struct PendingBase {
    implementor: TypeId,
    file: PathBuf,
    line: u32,
    base: String,
}

#[derive(Default)]
struct ClassMeta {
    direct_contract: bool,
    protocol: bool,
    method_count: u32,
    has_abstractmethod: bool,
}

impl FrontendHooks for PythonHooks {
    fn language_id(&self) -> LanguageId {
        LanguageId::python()
    }

    fn language_for_file(&self, _file: &SourceFile) -> Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn collect_file(
        &self,
        _cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        let package_id = package_id_for_file(&file.relative_path);
        let mut collector = FileCollector {
            file,
            source: &file.contents,
            package_id,
            facts,
            pending: &mut self.pending.borrow_mut(),
            type_stack: Vec::new(),
            function_depth: 0,
        };
        collector.collect_imports(tree.root_node());
        collector.walk(tree.root_node());
        Ok(())
    }

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError> {
        facts.packages = build_directory_packages(LanguageId::python(), files);
        let pending = self.pending.borrow();
        resolve_imports(cx, files, &pending, facts);
        finalize_contracts(&pending, facts);
        resolve_implementations(&pending, facts);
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
    function_depth: u32,
}

struct TypeFrame {
    id: TypeId,
    qualified_name: String,
}

impl FileCollector<'_> {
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
            self.pending.imports.push(PendingImport {
                from_file: self.file.relative_path.clone(),
                from_package: self.package_id.clone(),
                line,
                module,
                names: Vec::new(),
                relative_level: 0,
                from_import: false,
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
            names.push(imported);
        }
        if names.is_empty() {
            let mut cursor = node.walk();
            if node
                .children(&mut cursor)
                .any(|child| child.kind() == "wildcard_import")
            {
                names.push("*".to_string());
            }
        }
        self.pending.imports.push(PendingImport {
            from_file: self.file.relative_path.clone(),
            from_package: self.package_id.clone(),
            line: line_of(node),
            module,
            names,
            relative_level,
            from_import: true,
        });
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
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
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
        let line = line_of(node);
        let qualified_name = match self.type_stack.last() {
            Some(parent) => format!("{}.{}", parent.qualified_name, name),
            None if self.function_depth > 0 => name.clone(),
            None => name.clone(),
        };
        let id = TypeId::new(
            &LanguageId::python(),
            &slash_path(&self.file.relative_path),
            &qualified_name,
            line,
        );
        let parent_type = self.type_stack.last().map(|frame| frame.id.clone());
        let nested_in_function = self.function_depth > 0;
        let is_nested = parent_type.is_some() || nested_in_function;

        let mut bases = Vec::new();
        let mut metaclass_contract = false;
        if let Some(supers) = node.child_by_field_name("superclasses") {
            collect_bases(supers, self.source, &mut bases, &mut metaclass_contract);
        }
        let aliases = self
            .pending
            .aliases
            .get(&self.file.relative_path)
            .cloned()
            .unwrap_or_default();
        let protocol = bases.iter().any(|base| is_protocol_base(base, &aliases));
        let direct_contract = metaclass_contract
            || protocol
            || bases.iter().any(|base| is_contract_base(base, &aliases));

        self.facts.types.push(TypeFact {
            id: id.clone(),
            name: name.clone(),
            qualified_name: qualified_name.clone(),
            package_id: self.package_id.clone(),
            file: self.file.relative_path.clone(),
            line,
            kind: if protocol {
                TypeKind::Interface
            } else if direct_contract {
                TypeKind::AbstractClass
            } else {
                TypeKind::Class
            },
            parent_type,
            is_contract: direct_contract,
            is_concrete: !direct_contract,
            is_nested,
            nested_in_function,
            is_static_nested: false,
        });
        self.pending.class_meta.insert(
            id.clone(),
            ClassMeta {
                direct_contract,
                protocol,
                method_count: 0,
                has_abstractmethod: false,
            },
        );
        for base in bases {
            self.pending.bases.push(PendingBase {
                implementor: id.clone(),
                file: self.file.relative_path.clone(),
                line,
                base,
            });
        }

        self.type_stack.push(TypeFrame { id, qualified_name });
        if let Some(body) = node.child_by_field_name("body") {
            self.walk_class_body(body);
        }
        self.type_stack.pop();
    }

    fn walk_class_body(&mut self, body: Node<'_>) {
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            let def = definition_node(child);
            if def.kind() == "function_definition" {
                if let Some(frame) = self.type_stack.last() {
                    if let Some(meta) = self.pending.class_meta.get_mut(&frame.id) {
                        meta.method_count += 1;
                        if function_is_abstractmethod(child, self.source) {
                            meta.has_abstractmethod = true;
                            meta.direct_contract = true;
                        }
                    }
                    if function_name(def, self.source) == "__init__" && self.function_depth == 0 {
                        self.emit_init_injection(def, frame.id.clone());
                    }
                }
            }
            self.walk(child);
        }
    }

    fn collect_function(&mut self, node: Node<'_>) {
        self.function_depth += 1;
        if let Some(body) = node.child_by_field_name("body") {
            self.walk(body);
        }
        self.function_depth -= 1;
    }

    fn emit_init_injection(&mut self, function: Node<'_>, type_id: TypeId) {
        let Some(params) = function.child_by_field_name("parameters") else {
            return;
        };
        let mut collaborators = Vec::new();
        let mut cursor = params.walk();
        for child in params.named_children(&mut cursor) {
            if let Some(name) = parameter_name(child, self.source) {
                if name != "self" && name != "cls" {
                    collaborators.push(name);
                }
            }
        }
        self.facts.injections.push(InjectionFact {
            type_id,
            site: InjectionSite::Initializer,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: self.file.relative_path.clone(),
            line: line_of(function),
        });
    }

    fn walk_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk(child);
        }
    }
}

fn definition_node(node: Node<'_>) -> Node<'_> {
    if node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    }
}

fn function_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|name| node_text(name, source).to_string())
        .unwrap_or_default()
}

fn function_is_abstractmethod(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "decorated_definition" {
        return false;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "decorator" {
            let text = node_text(child, source);
            if text.contains("abstractmethod") {
                return true;
            }
        }
    }
    false
}

fn parameter_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(node, source).to_string()),
        "default_parameter" | "typed_default_parameter" => node
            .child_by_field_name("name")
            .map(|name| node_text(name, source).to_string()),
        "typed_parameter" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "identifier" {
                    return Some(node_text(child, source).to_string());
                }
                if child.kind() == "list_splat_pattern"
                    || child.kind() == "dictionary_splat_pattern"
                {
                    return splat_name(child, source);
                }
            }
            None
        }
        "list_splat_pattern" | "dictionary_splat_pattern" => splat_name(node, source),
        _ => None,
    }
}

fn splat_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "identifier" {
            return Some(node_text(child, source).to_string());
        }
    }
    None
}

fn collect_bases(
    supers: Node<'_>,
    source: &str,
    bases: &mut Vec<String>,
    metaclass_contract: &mut bool,
) {
    let mut cursor = supers.walk();
    for child in supers.named_children(&mut cursor) {
        if child.kind() == "keyword_argument" {
            let name = child
                .child_by_field_name("name")
                .map(|n| node_text(n, source))
                .unwrap_or("");
            if name == "metaclass" {
                if let Some(value) = child.child_by_field_name("value") {
                    let text = base_text(value, source);
                    if is_abcmeta_name(&text) {
                        *metaclass_contract = true;
                    }
                }
            }
            continue;
        }
        let text = base_text(child, source);
        if !text.is_empty() {
            bases.push(text);
        }
    }
}

fn base_text(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "attribute" | "dotted_name" => node_text(node, source).to_string(),
        "subscript" => node
            .child_by_field_name("value")
            .map(|value| base_text(value, source))
            .unwrap_or_else(|| node_text(node, source).to_string()),
        "call" => node
            .child_by_field_name("function")
            .map(|func| base_text(func, source))
            .unwrap_or_default(),
        _ => node_text(node, source).to_string(),
    }
}

fn is_abcmeta_name(name: &str) -> bool {
    matches!(name, "ABCMeta" | "abc.ABCMeta" | "typing.ABCMeta") || name.ends_with(".ABCMeta")
}

fn is_contract_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    let resolved = resolve_alias(base, aliases);
    is_abc_or_protocol(&resolved) || is_abc_or_protocol(base)
}

fn is_protocol_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    let resolved = resolve_alias(base, aliases);
    is_protocol_name(&resolved) || is_protocol_name(base)
}

fn is_protocol_name(name: &str) -> bool {
    matches!(
        name,
        "Protocol" | "typing.Protocol" | "typing_extensions.Protocol"
    ) || name.ends_with(".Protocol")
}

fn resolve_alias(name: &str, aliases: &HashMap<String, String>) -> String {
    if let Some(mapped) = aliases.get(name) {
        return mapped.clone();
    }
    if let Some((head, tail)) = name.split_once('.') {
        if let Some(mapped) = aliases.get(head) {
            return format!("{mapped}.{tail}");
        }
    }
    name.to_string()
}

fn is_abc_or_protocol(name: &str) -> bool {
    matches!(
        name,
        "ABC"
            | "abc.ABC"
            | "Protocol"
            | "typing.Protocol"
            | "typing_extensions.Protocol"
            | "ABCMeta"
            | "abc.ABCMeta"
    ) || name.ends_with(".ABC")
        || name.ends_with(".Protocol")
        || name.ends_with(".ABCMeta")
}

fn import_name_and_alias(node: Node<'_>, source: &str) -> (String, String) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_else(|| name.clone());
        (name, alias)
    } else {
        let name = node_text(node, source).to_string();
        let alias = name.split('.').next().unwrap_or(&name).to_string();
        (name, alias)
    }
}

fn parse_from_module(node: Node<'_>, source: &str) -> (usize, String) {
    if node.kind() == "relative_import" {
        let text = node_text(node, source);
        let level = text.chars().take_while(|ch| *ch == '.').count();
        let module = text.trim_start_matches('.').to_string();
        (level, module)
    } else {
        (0, node_text(node, source).to_string())
    }
}

fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

fn package_name_for_file(relative: &Path) -> String {
    let dir = relative.parent().unwrap_or_else(|| Path::new(""));
    if dir.as_os_str().is_empty() {
        ".".to_string()
    } else {
        slash_path(dir)
    }
}

fn package_id_for_file(relative: &Path) -> PackageId {
    PackageId::new(&LanguageId::python(), &package_name_for_file(relative))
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

fn resolve_imports(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
) {
    let index = ModuleIndex::build(cx, files);
    let mut seen_edges: HashSet<(String, String, u32, String)> = HashSet::new();
    for import in &pending.imports {
        let resolved = index.resolve(import);
        if resolved.is_empty() {
            let target = import_target_label(import);
            facts.unresolved.push(UnresolvedDependency {
                from_package: Some(import.from_package.clone()),
                from_file: import.from_file.clone(),
                line: import.line,
                target,
                external: index.is_external(import),
            });
            continue;
        }
        for target in resolved {
            if target.relative_path == import.from_file {
                continue;
            }
            let key = (
                slash_path(&import.from_file),
                slash_path(&target.relative_path),
                import.line,
                import_target_label(import),
            );
            if !seen_edges.insert(key) {
                continue;
            }
            facts.edges.push(EdgeFact {
                from_package: import.from_package.clone(),
                from_file: import.from_file.clone(),
                to_package: package_id_for_file(&target.relative_path),
                to_file: Some(target.relative_path.clone()),
                line: import.line,
                raw_target: import_target_label(import),
            });
        }
    }
}

fn import_target_label(import: &PendingImport) -> String {
    if import.relative_level > 0 {
        format!("{}{}", ".".repeat(import.relative_level), import.module)
    } else {
        import.module.clone()
    }
}

struct ModuleIndex {
    by_module: HashMap<String, Vec<PathBuf>>,
    by_path: HashMap<PathBuf, SourceFile>,
    project_prefixes: HashSet<String>,
    roots: Vec<PathBuf>,
}

impl ModuleIndex {
    fn build(cx: &ExtractContext, files: &[SourceFile]) -> Self {
        let mut by_module: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let mut by_path = HashMap::new();
        let mut project_prefixes = HashSet::new();
        let roots = search_roots(cx);
        for file in files {
            by_path.insert(file.relative_path.clone(), file.clone());
            if let Some(stem) = file.relative_path.file_stem().and_then(|s| s.to_str()) {
                if stem != "__init__" {
                    project_prefixes.insert(stem.to_string());
                }
            }
            if let Some(dir) = file.relative_path.parent() {
                for part in dir.iter() {
                    project_prefixes.insert(part.to_string_lossy().to_string());
                }
            }
            for root in &roots {
                if let Some(module) = module_name_for_file(&file.relative_path, root) {
                    if let Some(prefix) = module.split('.').next() {
                        project_prefixes.insert(prefix.to_string());
                    }
                    by_module
                        .entry(module)
                        .or_default()
                        .push(file.relative_path.clone());
                }
            }
        }
        Self {
            by_module,
            by_path,
            project_prefixes,
            roots,
        }
    }

    fn resolve(&self, import: &PendingImport) -> Vec<SourceFile> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        if import.relative_level > 0 {
            if let Some(dir) = relative_dir(&import.from_file, import.relative_level) {
                self.collect_from_dir(&dir, import, &mut found, &mut seen);
            }
            return found;
        }
        if import.from_import {
            let mut submodule_hit = false;
            for name in &import.names {
                if name == "*" {
                    continue;
                }
                let candidate = if import.module.is_empty() {
                    name.clone()
                } else {
                    format!("{}.{}", import.module, name)
                };
                if let Some(file) = self.lookup_module(&candidate, &import.from_file) {
                    submodule_hit = true;
                    if seen.insert(file.relative_path.clone()) {
                        found.push(file);
                    }
                }
            }
            if !submodule_hit {
                if let Some(file) = self.lookup_module(&import.module, &import.from_file) {
                    if seen.insert(file.relative_path.clone()) {
                        found.push(file);
                    }
                }
            }
        } else if let Some(file) = self.lookup_module(&import.module, &import.from_file) {
            found.push(file);
        }
        found
    }

    fn collect_from_dir(
        &self,
        dir: &Path,
        import: &PendingImport,
        found: &mut Vec<SourceFile>,
        seen: &mut BTreeSet<PathBuf>,
    ) {
        let module_dir = if import.module.is_empty() {
            dir.to_path_buf()
        } else {
            dir.join(import.module.replace('.', "/"))
        };
        if import.from_import {
            let mut submodule_hit = false;
            for name in &import.names {
                if name == "*" {
                    continue;
                }
                if let Some(file) = self.lookup_path(&module_dir.join(name)) {
                    submodule_hit = true;
                    if seen.insert(file.relative_path.clone()) {
                        found.push(file);
                    }
                }
            }
            if !submodule_hit {
                if let Some(file) = self.lookup_path(&module_dir) {
                    if seen.insert(file.relative_path.clone()) {
                        found.push(file);
                    }
                }
            }
        } else if let Some(file) = self.lookup_path(&module_dir) {
            if seen.insert(file.relative_path.clone()) {
                found.push(file);
            }
        }
    }

    fn lookup_module(&self, module: &str, from_file: &Path) -> Option<SourceFile> {
        if module.is_empty() {
            return None;
        }
        if let Some(paths) = self.by_module.get(module) {
            if paths.len() == 1 {
                return self.by_path.get(&paths[0]).cloned();
            }
            let from_dir = from_file.parent().unwrap_or_else(|| Path::new(""));
            if let Some(path) = paths.iter().find(|path| path.starts_with(from_dir)) {
                return self.by_path.get(path).cloned();
            }
            return paths
                .first()
                .and_then(|path| self.by_path.get(path).cloned());
        }
        let rel = PathBuf::from(module.replace('.', "/"));
        for root in &self.roots {
            let base = if root == Path::new(".") || root.as_os_str().is_empty() {
                rel.clone()
            } else if root.is_absolute() {
                continue;
            } else {
                root.join(&rel)
            };
            if let Some(file) = self.lookup_path(&base) {
                return Some(file);
            }
        }
        self.lookup_path(&rel)
    }

    fn lookup_path(&self, path: &Path) -> Option<SourceFile> {
        let module_py = if path.extension().and_then(|e| e.to_str()) == Some("py") {
            path.to_path_buf()
        } else {
            PathBuf::from(format!("{}.py", slash_path(path)))
        };
        let init_py = path.join("__init__.py");
        self.by_path
            .get(&module_py)
            .or_else(|| self.by_path.get(&init_py))
            .or_else(|| {
                self.by_path.iter().find_map(|(key, file)| {
                    if slash_path(key) == slash_path(&module_py)
                        || slash_path(key) == slash_path(&init_py)
                    {
                        Some(file)
                    } else {
                        None
                    }
                })
            })
            .cloned()
    }

    fn is_external(&self, import: &PendingImport) -> bool {
        if import.relative_level > 0 {
            return false;
        }
        let top = import
            .module
            .split('.')
            .next()
            .unwrap_or(import.module.as_str());
        !self.project_prefixes.contains(top)
    }
}

fn relative_dir(from_file: &Path, level: usize) -> Option<PathBuf> {
    let mut dir = from_file.parent()?.to_path_buf();
    for _ in 1..level {
        dir = match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
    }
    Some(dir)
}

fn search_roots(cx: &ExtractContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.push(PathBuf::from("."));
    roots.push(cx.project_root.clone());
    for root in &cx.roots {
        roots.push(root.clone());
        if let Ok(relative) = root.strip_prefix(&cx.project_root) {
            roots.push(relative.to_path_buf());
        }
    }
    roots.push(PathBuf::from("src"));
    roots
}

fn module_name_for_file(relative: &Path, root: &Path) -> Option<String> {
    let stripped = if root == Path::new(".") || root.as_os_str().is_empty() {
        relative.to_path_buf()
    } else if relative.starts_with(root) {
        relative.strip_prefix(root).ok()?.to_path_buf()
    } else if root.is_absolute() {
        return None;
    } else {
        return None;
    };
    let mut parts: Vec<String> = stripped
        .iter()
        .map(|part| part.to_string_lossy().to_string())
        .collect();
    let file = parts.pop()?;
    if !file.ends_with(".py") {
        return None;
    }
    let stem = file.trim_end_matches(".py");
    if stem != "__init__" {
        parts.push(stem.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("."))
    }
}

fn finalize_contracts(pending: &Pending, facts: &mut LanguageFacts) {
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
            let meta = pending.class_meta.get(&ty.id);
            let direct = meta.map(|m| m.direct_contract).unwrap_or(ty.is_contract)
                || meta.map(|m| m.has_abstractmethod).unwrap_or(false);
            let inherits_contract = pending.bases.iter().any(|base| {
                base.implementor == ty.id
                    && lookup_type(facts, &base.file, &base.base, pending)
                        .and_then(|id| snapshot.get(&id).copied())
                        .unwrap_or(false)
            });
            let empty_subclass = meta
                .map(|m| m.method_count == 0 && inherits_contract)
                .unwrap_or(false);
            let is_contract = direct || empty_subclass;
            let protocol = meta.map(|m| m.protocol).unwrap_or(false);
            updates.push((ty.id.clone(), is_contract, protocol));
        }
        for (id, is_contract, protocol) in updates {
            if let Some(ty) = facts.types.iter_mut().find(|ty| ty.id == id) {
                if ty.is_contract != is_contract {
                    changed = true;
                }
                ty.is_contract = is_contract;
                ty.is_concrete = !is_contract;
                ty.kind = if protocol {
                    TypeKind::Interface
                } else if is_contract {
                    TypeKind::AbstractClass
                } else {
                    TypeKind::Class
                };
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
        if let Some(contract) = lookup_type(facts, &base.file, &base.base, pending) {
            if contract == base.implementor {
                continue;
            }
            facts.implementations.push(ImplementationFact {
                implementor: base.implementor.clone(),
                contract,
                file: base.file.clone(),
                line: base.line,
            });
        }
    }
}

fn lookup_type(
    facts: &LanguageFacts,
    file: &Path,
    base: &str,
    pending: &Pending,
) -> Option<TypeId> {
    let aliases = pending.aliases.get(file);
    let resolved = aliases
        .map(|map| resolve_alias(base, map))
        .unwrap_or_else(|| base.to_string());
    let simple = resolved.rsplit('.').next().unwrap_or(&resolved);

    let mut candidates: Vec<&TypeFact> = facts
        .types
        .iter()
        .filter(|ty| {
            ty.name == simple || ty.qualified_name == resolved || ty.qualified_name == base
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if let Some(same_file) = candidates.iter().find(|ty| ty.file == file) {
        return Some(same_file.id.clone());
    }
    if let Some(edge_file) = facts.edges.iter().find(|edge| {
        edge.from_file == file
            && (edge.raw_target == resolved
                || edge.raw_target == base
                || edge
                    .to_file
                    .as_ref()
                    .map(|path| {
                        candidates
                            .iter()
                            .any(|ty| ty.file == *path && ty.name == simple)
                    })
                    .unwrap_or(false))
    }) {
        if let Some(path) = &edge_file.to_file {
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
