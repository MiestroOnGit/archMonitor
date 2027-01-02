mod impls;
mod macros;
pub(crate) mod visibility;

use self::impls::ImplSource;
use self::macros::{call_parts, takes_trait};
use crate::index::ModuleIndex;
use crate::inject::collect_impl_injections;
use crate::paths::normalize_rel;
use crate::paths::{collect_use_items, gated_children, line_of, type_path_segments, UseItem};
use crate::pending::{Collected, MacroCall, PendingExtern, PendingUse};
use crate::scope::Scope;
use crate::types::record_type;
use archmonitor_plugin_api::{Site, SourceFile};
use extract_common::{node_text, Node, Tree};
use std::path::Path;

pub fn collect_file(
    index: &ModuleIndex,
    file: &SourceFile,
    tree: &Tree,
    collected: &mut Collected,
) {
    let relative = normalize_rel(&file.relative_path);
    let Some(file_module) = index.file_module(&relative) else {
        return;
    };
    let mut walker = ItemWalker {
        source: &file.contents,
        file: &relative,
        collected,
    };
    let mut aliases = Vec::new();
    walker.walk_items(
        tree.root_node(),
        &Scope::file_root(file_module.module.clone(), index.is_test_file(&relative)),
        &mut aliases,
        false,
    );
}

struct ItemWalker<'a> {
    source: &'a str,
    file: &'a Path,
    collected: &'a mut Collected,
}

impl ItemWalker<'_> {
    fn walk_items(
        &mut self,
        node: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
    ) {
        for (child, gated) in gated_children(node, self.source) {
            self.walk_child(child, &scope.for_child(gated), aliases, nested_scope);
        }
    }

    fn walk_child(
        &mut self,
        child: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
    ) {
        if !nested_scope && !scope.in_function && scope.parent_type.is_none() {
            if !scope.in_test {
                self.collected
                    .signatures
                    .record(child, self.source, &scope.module, self.file);
            }
            self.collected
                .visibility
                .record(child, self.source, scope, self.file);
        }
        match child.kind() {
            "use_declaration" => self.collect_use(child, scope, aliases),
            "extern_crate_declaration" => self.collect_extern(child, scope),
            "mod_item" => self.collect_mod(child, scope, nested_scope),
            "struct_item" | "enum_item" | "union_item" | "trait_item" => {
                self.collect_type(child, scope, aliases, nested_scope);
            }
            "type_item" => self.collect_alias(child),
            "impl_item" => self.handle_impl(child, scope, aliases, nested_scope),
            "function_item" => self.collect_function(child, scope, aliases),
            "macro_definition" | "macro_invocation" | "expression_statement" => {
                self.collect_macro(child, scope, aliases);
                self.walk_other(child, scope, aliases, nested_scope);
            }
            "ERROR" => self.walk_items(child, scope, aliases, nested_scope),
            _ => self.walk_other(child, scope, aliases, nested_scope),
        }
    }

    fn walk_other(
        &mut self,
        child: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
    ) {
        if is_error_node(child) {
            self.walk_items(child, scope, aliases, nested_scope);
            return;
        }
        if nested_scope {
            self.walk_nested(child, scope, aliases);
        }
    }

    fn walk_nested(&mut self, node: Node<'_>, scope: &Scope, aliases: &mut Vec<UseItem>) {
        match node.kind() {
            "struct_item" | "enum_item" | "union_item" | "trait_item" => {
                self.collect_nested_type(node, scope, aliases);
            }
            "impl_item" => self.handle_impl(node, scope, aliases, true),
            "function_item" => self.collect_function(node, scope, aliases),
            "mod_item" => self.collect_nested_mod(node, scope),
            "use_declaration" => self.collect_use(node, scope, aliases),
            _ => self.walk_nested_children(node, scope, aliases),
        }
    }

    fn walk_nested_children(&mut self, node: Node<'_>, scope: &Scope, aliases: &mut Vec<UseItem>) {
        for (child, gated) in gated_children(node, self.source) {
            self.walk_nested(child, &scope.for_child(gated), aliases);
        }
    }

    fn collect_use(&mut self, node: Node<'_>, scope: &Scope, aliases: &mut Vec<UseItem>) {
        let mut items = Vec::new();
        collect_use_items(node, self.source, &[], &mut items);
        for (item, ranges) in items {
            aliases.push(item.clone());
            self.collected.uses.push(PendingUse {
                from_module: scope.module.clone(),
                from_file: self.file.to_path_buf(),
                line: line_of(node),
                item,
                ranges,
                in_test: scope.in_test,
            });
        }
    }

    fn collect_alias(&mut self, node: Node<'_>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let Some(ty) = node.child_by_field_name("type") else {
            return;
        };
        if !crate::paths::transparent_alias(node, ty, self.source) {
            return;
        }
        if let Some(site) = crate::paths::type_site(self.file, ty) {
            self.collected
                .data_types
                .note_alias(self.file, node_text(name, self.source));
            self.collected
                .aliases
                .push((Site::new(self.file, name.byte_range()), site));
        }
    }

    fn collect_extern(&mut self, child: Node<'_>, scope: &Scope) {
        let Some(name) = child.child_by_field_name("name") else {
            return;
        };
        self.collected.externs.push(PendingExtern {
            from_module: scope.module.clone(),
            from_file: self.file.to_path_buf(),
            line: line_of(child),
            name: node_text(name, self.source).to_string(),
            in_test: scope.in_test,
        });
    }

    fn collect_mod(&mut self, child: Node<'_>, scope: &Scope, nested_scope: bool) {
        let Some(name_node) = child.child_by_field_name("name") else {
            return;
        };
        let name = node_text(name_node, self.source);
        let mut inner = scope.clone();
        inner.module = format!("{}::{name}", scope.module);
        self.collected.modules.insert(
            Site::new(self.file, name_node.byte_range()),
            inner.module.clone(),
        );
        let Some(body) = child.child_by_field_name("body") else {
            return;
        };
        inner.nested = nested_scope;
        let mut inner_aliases = Vec::new();
        self.walk_items(body, &inner, &mut inner_aliases, nested_scope);
    }

    fn collect_nested_mod(&mut self, node: Node<'_>, scope: &Scope) {
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        let Some(name_node) = node.child_by_field_name("name") else {
            return;
        };
        let name = node_text(name_node, self.source);
        let mut inner = scope.clone();
        inner.module = format!("{}::{name}", scope.module);
        inner.parent_type = None;
        inner.parent_qualified = None;
        inner.nested = false;
        inner.in_function = false;
        let mut inner_aliases = Vec::new();
        self.walk_items(body, &inner, &mut inner_aliases, false);
    }

    fn collect_type(
        &mut self,
        child: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
    ) {
        let Some((type_id, qualified)) = record_type(
            child,
            self.source,
            self.file,
            scope,
            nested_scope,
            self.collected,
        ) else {
            return;
        };
        let derived = self.impl_source(scope, aliases).derives(child);
        self.collected.impls.extend(derived);
        self.walk_trait_body(child, scope, aliases, type_id, qualified);
    }

    fn walk_trait_body(
        &mut self,
        child: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        type_id: archmonitor_plugin_api::TypeId,
        qualified: String,
    ) {
        if child.kind() != "trait_item" {
            return;
        }
        let Some(body) = child.child_by_field_name("body") else {
            return;
        };
        let mut inner = scope.clone();
        inner.parent_type = Some(type_id);
        inner.parent_qualified = Some(qualified);
        inner.nested = true;
        self.walk_nested(body, &inner, aliases);
    }

    fn collect_nested_type(&mut self, node: Node<'_>, scope: &Scope, aliases: &mut Vec<UseItem>) {
        let Some((type_id, qualified)) =
            record_type(node, self.source, self.file, scope, true, self.collected)
        else {
            return;
        };
        self.walk_nested_type_body(node, scope, aliases, type_id, qualified);
    }

    fn walk_nested_type_body(
        &mut self,
        node: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        type_id: archmonitor_plugin_api::TypeId,
        qualified: String,
    ) {
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        let mut inner = scope.clone();
        inner.parent_type = Some(type_id);
        inner.parent_qualified = Some(qualified);
        inner.nested = true;
        self.walk_nested(body, &inner, aliases);
    }

    fn collect_function(&mut self, node: Node<'_>, scope: &Scope, aliases: &mut Vec<UseItem>) {
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        let mut inner = scope.clone();
        inner.nested = true;
        inner.in_function = true;
        self.walk_nested(body, &inner, aliases);
    }

    fn handle_impl(
        &mut self,
        node: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
    ) {
        let type_path = impl_type_path(node, self.source);
        let found = self.impl_source(scope, aliases).impl_block(node);
        self.collected.impls.extend(found);
        self.walk_impl_body(node, scope, aliases, nested_scope, &type_path);
    }

    fn collect_macro(&mut self, node: Node<'_>, scope: &Scope, aliases: &[UseItem]) {
        let found = self.impl_source(scope, aliases).in_macro(node);
        self.collected.impls.extend(found);
        let text = node_text(node, self.source);
        if node.kind() == "macro_definition" {
            self.collected.trait_macros.extend(takes_trait(text));
        } else if let Some((name, words)) = call_parts(text) {
            self.collected.macro_calls.push(MacroCall {
                name,
                words,
                from_module: scope.module.clone(),
                aliases: aliases.to_vec(),
            });
        }
    }

    fn impl_source<'b>(&'b self, scope: &'b Scope, aliases: &'b [UseItem]) -> ImplSource<'b> {
        ImplSource {
            source: self.source,
            file: self.file,
            scope,
            aliases,
        }
    }

    fn walk_impl_body(
        &mut self,
        node: Node<'_>,
        scope: &Scope,
        aliases: &mut Vec<UseItem>,
        nested_scope: bool,
        type_path: &[String],
    ) {
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        collect_impl_injections(
            body,
            self.source,
            self.file,
            &scope.module,
            self.collected,
            type_path,
            aliases,
        );
        let inner = impl_scope(scope, nested_scope, type_path);
        self.walk_nested(body, &inner, aliases);
    }
}

fn impl_type_path(node: Node<'_>, source: &str) -> Vec<String> {
    node.child_by_field_name("type")
        .map(|ty| type_path_segments(ty, source))
        .unwrap_or_default()
}

fn impl_scope(scope: &Scope, nested_scope: bool, type_path: &[String]) -> Scope {
    let mut inner = scope.clone();
    inner.nested = true;
    if nested_scope {
        inner.in_function = scope.in_function;
    }
    if let Some(name) = type_path.last() {
        inner.parent_qualified = Some(impl_parent_qualified(scope, name));
    }
    inner
}

fn impl_parent_qualified(scope: &Scope, name: &str) -> String {
    match &scope.parent_qualified {
        Some(parent) => format!("{parent}::{name}"),
        None => format!("{}::{name}", scope.module),
    }
}

fn is_error_node(child: Node<'_>) -> bool {
    child.is_error() || (child.has_error() && !child.is_named())
}
