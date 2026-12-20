use crate::extract::finalize_packages;
use crate::syntax::{
    child_of_kind, declaration_name, is_jdk_or_external_prefix, is_type_declaration, line_of,
    named_children, package_name, type_node_name,
};
use archmonitor_plugin_api::{
    EdgeFact, ExtractContext, ImplementationFact, LanguageFacts, PackageId, SourceFile, TypeFact,
    UnresolvedDependency,
};
use extract_common::{language_from_fn, parse_source};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tree_sitter::Node;

struct TypeIndex {
    types: Vec<TypeFact>,
    by_qualified: HashMap<String, Vec<usize>>,
    packages: HashSet<String>,
}

impl TypeIndex {
    fn new(facts: &LanguageFacts) -> Self {
        let mut by_qualified: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, ty) in facts.types.iter().enumerate() {
            by_qualified
                .entry(ty.qualified_name.clone())
                .or_default()
                .push(idx);
        }
        let packages = facts
            .packages
            .iter()
            .map(|package| package.name.clone())
            .collect();
        Self {
            types: facts.types.clone(),
            by_qualified,
            packages,
        }
    }

    fn unique_qualified(&self, name: &str) -> Option<&TypeFact> {
        let matches = self.by_qualified.get(name)?;
        if matches.len() == 1 {
            Some(&self.types[matches[0]])
        } else {
            None
        }
    }

    fn types_in_package(&self, package: &str, simple: &str) -> Vec<&TypeFact> {
        self.types
            .iter()
            .filter(|ty| {
                ty.name == simple && ty.parent_type.is_none() && package_of_type(ty) == package
            })
            .collect()
    }
}

pub fn resolve(_cx: &ExtractContext, files: &[SourceFile], facts: &mut LanguageFacts) {
    finalize_packages(facts);
    resolve_imports(facts);
    resolve_implementations(files, facts);
    facts.packages.sort_by(|a, b| a.name.cmp(&b.name));
    facts.types.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.qualified_name.cmp(&b.qualified_name))
    });
    facts.edges.sort_by(|a, b| {
        a.from_file
            .cmp(&b.from_file)
            .then(a.line.cmp(&b.line))
            .then(a.raw_target.cmp(&b.raw_target))
    });
    facts.implementations.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.implementor.as_str().cmp(b.implementor.as_str()))
            .then(a.contract.as_str().cmp(b.contract.as_str()))
    });
    facts.injections.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.type_id.as_str().cmp(b.type_id.as_str()))
    });
    facts.unresolved.sort_by(|a, b| {
        a.from_file
            .cmp(&b.from_file)
            .then(a.line.cmp(&b.line))
            .then(a.target.cmp(&b.target))
    });
}

fn resolve_imports(facts: &mut LanguageFacts) {
    let pending = std::mem::take(&mut facts.unresolved);
    let index = TypeIndex::new(facts);

    for item in pending {
        match resolve_import_target(&item.target, &index) {
            ImportResolution::Package { package, file } => {
                if let Some(from_package) = item.from_package.clone() {
                    facts.edges.push(EdgeFact {
                        from_package,
                        from_file: item.from_file,
                        to_package: PackageId::new(
                            &archmonitor_plugin_api::LanguageId::java(),
                            &package,
                        ),
                        to_file: file,
                        line: item.line,
                        raw_target: item.target,
                    });
                }
            }
            ImportResolution::Unresolved { external } => {
                facts
                    .unresolved
                    .push(UnresolvedDependency { external, ..item });
            }
        }
    }
}

enum ImportResolution {
    Package {
        package: String,
        file: Option<PathBuf>,
    },
    Unresolved {
        external: bool,
    },
}

fn resolve_import_target(target: &str, index: &TypeIndex) -> ImportResolution {
    let wildcard = target.ends_with(".*");
    let path = target.trim_end_matches(".*");

    if wildcard {
        if index.packages.contains(path) {
            return ImportResolution::Package {
                package: path.to_string(),
                file: None,
            };
        }
        if let Some(ty) = index.unique_qualified(path) {
            return ImportResolution::Package {
                package: package_of_type(ty).to_string(),
                file: Some(ty.file.clone()),
            };
        }
        return unresolved_import(path, index);
    }

    if let Some(ty) = index.unique_qualified(path) {
        return ImportResolution::Package {
            package: package_of_type(ty).to_string(),
            file: Some(ty.file.clone()),
        };
    }

    if let Some((parent, _)) = path.rsplit_once('.') {
        if let Some(ty) = index.unique_qualified(parent) {
            return ImportResolution::Package {
                package: package_of_type(ty).to_string(),
                file: Some(ty.file.clone()),
            };
        }
        if index.packages.contains(parent) {
            let simple = path.rsplit('.').next().unwrap_or(path);
            let matches = index.types_in_package(parent, simple);
            if matches.len() == 1 {
                return ImportResolution::Package {
                    package: parent.to_string(),
                    file: Some(matches[0].file.clone()),
                };
            }
            return ImportResolution::Unresolved {
                external: is_external_import(path, index),
            };
        }
    }

    if index.packages.contains(path) {
        return ImportResolution::Package {
            package: path.to_string(),
            file: None,
        };
    }

    unresolved_import(path, index)
}

fn unresolved_import(path: &str, index: &TypeIndex) -> ImportResolution {
    ImportResolution::Unresolved {
        external: is_external_import(path, index),
    }
}

fn is_external_import(path: &str, index: &TypeIndex) -> bool {
    if is_jdk_or_external_prefix(path) {
        return true;
    }
    !is_project_looking(path, index)
}

fn is_project_looking(path: &str, index: &TypeIndex) -> bool {
    if index.packages.iter().any(|package| {
        !package.is_empty()
            && (path == package
                || path.starts_with(&format!("{package}."))
                || package.starts_with(&format!("{path}.")))
    }) {
        return true;
    }
    let import_root = path.split('.').next().unwrap_or(path);
    index.packages.iter().any(|package| {
        package
            .split('.')
            .next()
            .is_some_and(|root| !root.is_empty() && root == import_root)
    })
}

fn resolve_implementations(files: &[SourceFile], facts: &mut LanguageFacts) {
    let language: tree_sitter::Language = tree_sitter_java::LANGUAGE.into();
    let language = language_from_fn(language);
    let index_types = facts.types.clone();
    for file in files {
        let Ok(tree) = parse_source(language.clone(), &file.contents) else {
            continue;
        };
        let source = file.contents.as_str();
        let package = package_name(tree.root_node(), source);
        let imports = file_imports(tree.root_node(), source);
        let mut walker = ImplWalker {
            source,
            file: &file.relative_path,
            package: &package,
            imports: &imports,
            types: &index_types,
            stack: Vec::new(),
            facts,
        };
        walk_implementations(tree.root_node(), &mut walker);
    }
}

struct ImplWalker<'a> {
    source: &'a str,
    file: &'a Path,
    package: &'a str,
    imports: &'a [String],
    types: &'a [TypeFact],
    stack: Vec<TypeFact>,
    facts: &'a mut LanguageFacts,
}

fn walk_implementations(node: Node<'_>, walker: &mut ImplWalker<'_>) {
    if is_type_declaration(node.kind()) {
        if let Some(fact) = find_type_fact(walker, node) {
            emit_contracts(node, &fact, walker);
            walker.stack.push(fact);
            if let Some(body) = node.child_by_field_name("body") {
                for child in named_children(body) {
                    walk_implementations(child, walker);
                }
            }
            walker.stack.pop();
            return;
        }
        for child in named_children(node) {
            walk_implementations(child, walker);
        }
        return;
    }

    if node.kind() == "object_creation_expression" || node.kind() == "enum_constant" {
        if let Some(fact) = find_anonymous_fact(walker, node) {
            emit_anonymous_contracts(node, &fact, walker);
            walker.stack.push(fact);
            let body = named_children(node)
                .into_iter()
                .find(|child| child.kind() == "class_body")
                .or_else(|| node.child_by_field_name("body"));
            if let Some(body) = body {
                for child in named_children(body) {
                    walk_implementations(child, walker);
                }
            }
            walker.stack.pop();
            for child in named_children(node) {
                if child.kind() != "class_body" && child.kind() != "enum_constant" {
                    walk_implementations(child, walker);
                }
            }
            return;
        }
    }

    for child in named_children(node) {
        walk_implementations(child, walker);
    }
}

fn find_type_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let name = declaration_name(node, walker.source)?;
    let line = line_of(node);
    walker
        .types
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line && ty.name == name)
        .cloned()
}

fn find_anonymous_fact(walker: &ImplWalker<'_>, node: Node<'_>) -> Option<TypeFact> {
    let line = line_of(node);
    let name = format!("$anon{line}");
    walker
        .types
        .iter()
        .find(|ty| ty.file == walker.file && ty.line == line && ty.name == name)
        .cloned()
}

fn emit_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if let Some(superclass) = node.child_by_field_name("superclass") {
        if let Some(name) = first_type_name(superclass, walker.source) {
            contracts.push((name, line_of(superclass)));
        }
    }
    if let Some(interfaces) = node.child_by_field_name("interfaces") {
        collect_type_list_names(interfaces, walker.source, &mut contracts);
    }
    if let Some(extends) = child_of_kind(node, "extends_interfaces") {
        collect_type_list_names(extends, walker.source, &mut contracts);
    }
    record_resolved_contracts(implementor, contracts, walker);
}

fn emit_anonymous_contracts(node: Node<'_>, implementor: &TypeFact, walker: &mut ImplWalker<'_>) {
    let mut contracts = Vec::new();
    if node.kind() == "object_creation_expression" {
        if let Some(ty) = node.child_by_field_name("type") {
            if let Some(name) = type_node_name(ty, walker.source) {
                contracts.push((name, line_of(ty)));
            }
        }
    } else if node.kind() == "enum_constant" {
        if let Some(parent) = walker.stack.last() {
            contracts.push((parent.qualified_name.clone(), line_of(node)));
        }
    }
    record_resolved_contracts(implementor, contracts, walker);
}

fn record_resolved_contracts(
    implementor: &TypeFact,
    contracts: Vec<(String, u32)>,
    walker: &mut ImplWalker<'_>,
) {
    for (raw, line) in contracts {
        if raw == "java.lang.Object" || raw == "Object" || raw == implementor.qualified_name {
            continue;
        }
        if let Some(contract) = resolve_type_name(&raw, implementor, walker) {
            if contract.id == implementor.id {
                continue;
            }
            walker.facts.implementations.push(ImplementationFact {
                implementor: implementor.id.clone(),
                contract: contract.id,
                file: walker.file.to_path_buf(),
                line,
            });
        }
    }
}

fn resolve_type_name(raw: &str, current: &TypeFact, walker: &ImplWalker<'_>) -> Option<TypeFact> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }

    if let Some(found) = unique_qualified(walker.types, name) {
        return Some(found);
    }

    if name.contains('.') {
        if let Some(found) = resolve_nested_or_qualified(name, current, walker) {
            return Some(found);
        }
        return None;
    }

    // Nested types of the current type and enclosing types.
    for ancestor in walker.stack.iter().rev() {
        let nested = format!("{}.{}", ancestor.qualified_name, name);
        if let Some(found) = unique_qualified(walker.types, &nested) {
            return Some(found);
        }
    }
    let nested_here = format!("{}.{}", current.qualified_name, name);
    if let Some(found) = unique_qualified(walker.types, &nested_here) {
        return Some(found);
    }

    let same_file: Vec<_> = walker
        .types
        .iter()
        .filter(|ty| ty.file == walker.file && ty.name == name)
        .cloned()
        .collect();
    if same_file.len() == 1 {
        return Some(same_file[0].clone());
    }

    let package = walker.package;
    let same_package: Vec<_> = walker
        .types
        .iter()
        .filter(|ty| ty.parent_type.is_none() && ty.name == name && package_of_type(ty) == package)
        .cloned()
        .collect();
    if same_package.len() == 1 {
        return Some(same_package[0].clone());
    }

    for import in walker.imports {
        if import.ends_with(".*") {
            let pkg = import.trim_end_matches(".*");
            let candidate = if pkg.is_empty() {
                name.to_string()
            } else {
                format!("{pkg}.{name}")
            };
            if let Some(found) = unique_qualified(walker.types, &candidate) {
                return Some(found);
            }
            continue;
        }
        if import.rsplit('.').next() == Some(name) {
            if let Some(found) = unique_qualified(walker.types, import) {
                return Some(found);
            }
        }
    }

    None
}

fn resolve_nested_or_qualified(
    name: &str,
    current: &TypeFact,
    walker: &ImplWalker<'_>,
) -> Option<TypeFact> {
    let (head, tail) = name.split_once('.')?;
    if let Some(outer) = resolve_type_name(head, current, walker) {
        let nested = format!("{}.{}", outer.qualified_name, tail);
        if let Some(found) = unique_qualified(walker.types, &nested) {
            return Some(found);
        }
        // Tail may itself be nested: Outer.Inner.Deep
        if tail.contains('.') {
            return resolve_nested_or_qualified(&nested, current, walker);
        }
    }
    None
}

fn unique_qualified(types: &[TypeFact], name: &str) -> Option<TypeFact> {
    let matches: Vec<_> = types
        .iter()
        .filter(|ty| ty.qualified_name == name)
        .cloned()
        .collect();
    if matches.len() == 1 {
        Some(matches.into_iter().next().unwrap())
    } else {
        None
    }
}

fn first_type_name(node: Node<'_>, source: &str) -> Option<String> {
    named_children(node)
        .into_iter()
        .find_map(|child| type_node_name(child, source))
        .or_else(|| type_node_name(node, source))
}

fn collect_type_list_names(node: Node<'_>, source: &str, out: &mut Vec<(String, u32)>) {
    if let Some(name) = type_node_name(node, source) {
        if node.kind() != "super_interfaces"
            && node.kind() != "extends_interfaces"
            && node.kind() != "type_list"
            && node.kind() != "superclass"
        {
            out.push((name, line_of(node)));
            return;
        }
    }
    for child in named_children(node) {
        collect_type_list_names(child, source, out);
    }
}

fn file_imports(root: Node<'_>, source: &str) -> Vec<String> {
    let mut imports = Vec::new();
    for child in named_children(root) {
        if child.kind() != "import_declaration" {
            continue;
        }
        let mut parts = Vec::new();
        let mut wildcard = false;
        for part in named_children(child) {
            match part.kind() {
                "identifier" | "scoped_identifier" => {
                    parts.push(crate::syntax::dotted_name(part, source))
                }
                "asterisk" => wildcard = true,
                _ => {}
            }
        }
        let mut target = parts.join(".");
        if target.is_empty() {
            continue;
        }
        if wildcard {
            target.push_str(".*");
        }
        imports.push(target);
    }
    imports
}

fn package_of_type(ty: &TypeFact) -> &str {
    ty.package_id
        .as_str()
        .strip_prefix("java:")
        .unwrap_or(ty.package_id.as_str())
}
