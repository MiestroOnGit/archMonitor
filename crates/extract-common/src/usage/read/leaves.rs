//! The names and words in a file.

use super::{Inside, Reader};
use crate::ts::node_text;
use crate::usage::file_facts::{Looks, NamedUse};
use crate::usage::modules::{Imported, ScopedImport};
use crate::usage::names::Naming;
use crate::usage::syntax::UsageSyntax;
use crate::usage::words::{names_in_text, use_of, words_in};
use archmonitor_plugin_api::UseTarget;
use tree_sitter::Node;

impl<'t, S: UsageSyntax> Reader<'t, '_, S> {
    pub(super) fn read_leaf(&mut self, node: Node<'t>, inside: Inside<'_>) {
        let (start, text) = (node.start_byte(), node_text(node, self.source));
        // After an error, the grammar may take the code between two strings for a string.
        let is_code = || self.has_error && text.contains('\n');
        if node.is_named() && node.kind().contains("string") && !is_code() {
            self.facts.words.extend(names_in_text(text, start));
        } else if node.kind().starts_with("preproc_") || node.kind().contains("string") {
            self.facts.words.extend(words_in(text, start));
        } else if node.kind().ends_with("identifier") && !self.declared.contains(&start) {
            self.read_name(node, inside);
        }
    }

    fn read_name(&mut self, node: Node<'t>, inside: Inside<'_>) {
        let naming = match inside.in_error {
            true => Naming::Any,
            false => self.syntax.naming(&self.place(node)),
        };
        if matches!(naming, Naming::Nothing) {
            return;
        }
        let looks = self.looks(node, naming, inside.in_type.is_some());
        if matches!(looks, Looks::Free | Looks::Around(_)) && self.is_variable(node) {
            self.of_variables.push(self.facts.uses.len());
        }
        self.add_use(node, looks);
    }

    fn looks(&mut self, node: Node<'t>, naming: Naming<'t>, in_type: bool) -> Looks {
        match naming {
            Naming::Nothing => Looks::Nowhere,
            Naming::Mention => Looks::Nowhere,
            Naming::Any => Looks::Anywhere,
            Naming::Renamed => self.renamed(node),
            Naming::Member(receiver) => {
                let module = self.imported_module(receiver);
                Looks::In(self.expression(receiver, self.blocks.len()), module)
            }
            Naming::Direct(receiver) => {
                Looks::Directly(self.expression(receiver, self.blocks.len()), None)
            }
            Naming::Within(scope) => {
                let module = self.named_module(scope);
                Looks::Directly(self.expression(scope, self.blocks.len()), module)
            }
            // `total = property(total)` in the body of a class.
            Naming::Free if in_type => Looks::Anywhere,
            Naming::Free => Looks::Free,
            Naming::InModule(module) => Looks::InModule(self.named_module(module)),
            // The grammar may have lost the type around it.
            Naming::Around if self.has_error && self.facts.contexts[self.context].is_empty() => {
                Looks::Anywhere
            }
            Naming::Around => Looks::Around(self.context),
        }
    }

    /// What `total` stands for in `import { total as sum }`.
    fn renamed(&self, node: Node<'t>) -> Looks {
        let text = node_text(node, self.source);
        let import = self
            .facts
            .imports
            .iter()
            .rposition(|ScopedImport { import, .. }| {
                let is_item = match &import.what {
                    Imported::Item(item) | Imported::ItemOrModule(item) => item == text,
                    Imported::Module | Imported::Everything => false,
                };
                is_item && import.name != text
            });
        import.map_or(Looks::Anywhere, Looks::Imported)
    }

    /// Take each word that the grammar left out of the tree.
    pub(super) fn read_skipped(&mut self, error: Node<'t>) {
        let mut at = error.start_byte();
        for child in error.children(&mut error.walk()) {
            let skipped = self.source.get(at..child.start_byte()).unwrap_or("");
            self.facts.words.extend(words_in(skipped, at));
            at = child.end_byte();
        }
        let skipped = self.source.get(at..error.end_byte()).unwrap_or("");
        self.facts.words.extend(words_in(skipped, at));
    }

    fn add_use(&mut self, node: Node<'t>, looks: Looks) {
        let whole = node_text(node, self.source);
        let text = whole.trim_start_matches('#').trim_matches('`');
        let start = node.start_byte() + whole.find(text).unwrap_or(0);
        let arguments = self.syntax.arguments(&self.place(node));
        self.facts.uses.push(NamedUse {
            name: use_of(start..start + text.len(), arguments, UseTarget::Unknown),
            text: text.to_string(),
            looks,
        });
    }
}
