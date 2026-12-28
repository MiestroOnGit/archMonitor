//! The modules that the code in a file names.

use super::Reader;
use crate::functions::Scope;
use crate::ts::node_text;
use crate::usage::modules::{Imported, ModulePath, ModuleRead, ScopedImport};
use crate::usage::names::Value;
use crate::usage::syntax::UsageSyntax;
use tree_sitter::Node;

impl<'t, S: UsageSyntax> Reader<'t, '_, S> {
    pub(super) fn read_imports(&mut self, node: Node<'t>, scope: &Scope) {
        let imports = self.syntax.imports(&self.place(node));
        if imports.is_empty() {
            return;
        }
        let separator = self.syntax.traits().separator;
        let around = scope.path_for(node, self.source, separator);
        let mut inner = around.map(|around| {
            let mut path = self.facts.module.path.clone();
            path.extend(around.split(separator).map(str::to_string));
            ModuleRead {
                path,
                ..ModuleRead::default()
            }
        });
        let module = inner.as_mut().unwrap_or(&mut self.facts.module);
        for import in imports.iter().filter(|it| it.is_shared) {
            module.others.push(import.name.clone());
            module.has_more |= import.what == Imported::Everything;
        }
        self.facts.inner_modules.extend(inner);

        let is_block = |node: &&Node<'_>| self.syntax.is_block(node.kind());
        let block = self.around.iter().rev().find(is_block);
        let scope = block.map_or(0..usize::MAX, |block| block.byte_range());
        let imports = imports.into_iter().map(|import| ScopedImport {
            import,
            scope: scope.clone(),
        });
        self.facts.imports.extend(imports);
    }

    /// The module that an expression names with the help of an import, by its number.
    pub(super) fn imported_module(&mut self, expression: Node<'t>) -> Option<usize> {
        if self.facts.imports.is_empty() {
            return None;
        }
        let path = self.module_path(expression)?;
        let first = path.names.first()?;
        let is_variable = |name: &str| self.blocks.iter().any(|block| block.contains_key(name));
        let is_imported = self.facts.imports.iter().any(|it| it.import.name == *first);
        (is_imported && !is_variable(first)).then(|| self.add_path(path))
    }

    /// The module that an expression names, whether or not the file imports it.
    pub(super) fn named_module(&mut self, expression: Node<'t>) -> Option<usize> {
        let path = self.module_path(expression)?;
        Some(self.add_path(path))
    }

    fn add_path(&mut self, path: ModulePath) -> usize {
        self.facts.paths.push(path);
        self.facts.paths.len() - 1
    }

    fn module_path(&self, expression: Node<'t>) -> Option<ModulePath> {
        let text = |node| node_text(node, self.source).to_string();
        let at = expression.start_byte();
        if matches!(expression.kind(), "crate" | "self" | "super") {
            return Some(ModulePath {
                at,
                names: Vec::new(),
                is_whole: true,
            });
        }
        match self.syntax.value(expression, self.source) {
            // `order` in `order::total()` of C++ may be a type or a namespace.
            Value::Name(name) | Value::Of(name) => Some(ModulePath {
                at,
                names: vec![text(name)],
                is_whole: false,
            }),
            Value::Member(outer, name) => {
                let mut path = self.module_path(outer)?;
                path.names.push(text(name));
                Some(path)
            }
            _ => None,
        }
    }
}
