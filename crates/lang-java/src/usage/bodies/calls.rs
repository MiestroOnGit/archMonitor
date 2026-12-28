//! What a call or a reference to a method reaches.

use super::Bodies;
use crate::syntax::{children, named_children};
use crate::usage::class_table::{Call, Ty, Unseen};
use extract_common::node_text;
use extract_common::usage::use_of;
use tree_sitter::Node;

impl Bodies<'_> {
    pub(super) fn visit_call(&mut self, node: Node<'_>) -> Ty {
        let object = node.child_by_field_name("object");
        let receiver = object.map(|object| self.visit(object));
        let arguments = node.child_by_field_name("arguments");
        let arguments = arguments.map(named_children).unwrap_or_default();
        let arguments = arguments.into_iter().filter(|it| !it.is_extra());
        let arguments: Vec<Ty> = arguments.map(|argument| self.visit(argument)).collect();
        let Some(name) = node.child_by_field_name("name") else {
            return Ty::Unknown;
        };
        let text = node_text(name, self.source);
        let call = match receiver {
            Some(receiver) => self.call_on(&receiver, text, Some(&arguments)),
            None => self.call_by_name(text, &arguments),
        };
        let count = Some(arguments.len());
        self.uses
            .push(use_of(name.byte_range(), count, call.target));
        call.returns
    }

    /// `Cart::total`
    pub(super) fn visit_reference(&mut self, node: Node<'_>) -> Ty {
        let parts = named_children(node);
        let (Some(first), Some(name)) = (parts.first(), children(node).pop()) else {
            return Ty::Unknown;
        };
        let receiver = if first.kind().ends_with("type") || first.kind() == "type_identifier" {
            self.resolve(&super::written_type(*first, self.source))
        } else {
            self.visit(*first)
        };
        if name.kind() == "identifier" {
            let call = self.call_on(&receiver, node_text(name, self.source), None);
            self.uses.push(use_of(name.byte_range(), None, call.target));
        }
        Ty::Unknown
    }

    fn call_on(&self, receiver: &Ty, name: &str, arguments: Option<&[Ty]>) -> Call {
        let table = &self.project.table;
        table.call(&self.project.declarations, receiver, name, arguments)
    }

    /// `total()`, a method of a type around the code or of a static import.
    fn call_by_name(&self, name: &str, arguments: &[Ty]) -> Call {
        let table = &self.project.table;
        let declarations = &self.project.declarations;
        let mut is_known = false;
        for class in self.classes_around() {
            let named = table.methods_named(class, name);
            if let Some(call) = table.choose(declarations, &named, Some(arguments)) {
                return call;
            }
            is_known |= !named.is_empty();
        }
        let imports: Vec<Option<usize>> = self.static_imports(name).collect();
        for class in imports.iter().flatten() {
            let named = table.methods_named(*class, name);
            if let Some(call) = table.choose(declarations, &named, Some(arguments)) {
                return call;
            }
        }
        let unseen = self.unseen_around();
        let is_outside =
            unseen == Unseen::Library || imports.contains(&None) || table.common.contains(&name);
        if is_outside && !is_known && unseen != Unseen::Something {
            Call::outside()
        } else {
            Call::default()
        }
    }
}
