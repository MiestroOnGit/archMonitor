//! The variables in the blocks around a place.

use super::Reader;
use crate::ts::node_text;
use crate::usage::declared::Variable;
use crate::usage::syntax::UsageSyntax;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

/// A variable of a block.
#[derive(Clone, Copy)]
pub(super) struct Bound<'t> {
    pub(super) binding: Binding<'t>,
    name: Node<'t>,
    value: Option<Node<'t>>,
    may_be_function: bool,
}

/// How a variable gets its type.
#[derive(Clone, Copy)]
pub(super) enum Binding<'t> {
    Type(Node<'t>),
    Value(Node<'t>),
    Unknown,
}

impl<'t, S: UsageSyntax> Reader<'t, '_, S> {
    /// Learn about the variables in the node before a name in it needs them.
    pub(super) fn open_block(&mut self, node: Node<'t>) {
        self.blocks.push(HashMap::new());
        self.declare_variables(node);
    }

    fn declare_variables(&mut self, node: Node<'t>) {
        for variable in self.syntax.variables(&self.place(node)) {
            // The name in `{ total } = cart` is a member of the cart, too.
            if !variable.name.kind().starts_with("shorthand") {
                self.declared.insert(variable.name.start_byte());
            }
            if !variable.is_field {
                self.bind(variable);
            }
        }
        self.around.push(node);
        for child in node.named_children(&mut node.walk()) {
            if child.child_count() > 0 && !self.syntax.is_block(child.kind()) {
                self.declare_variables(child);
            }
        }
        self.around.pop();
    }

    fn bind(&mut self, variable: Variable<'t>) {
        let name = node_text(variable.name, self.source);
        let binding = binding(variable);
        let source = self.source;
        let block = self.blocks.last_mut().expect("a block is open");
        let bound = Bound {
            binding,
            name: variable.name,
            value: variable.value,
            may_be_function: variable.may_be_function,
        };
        let known = &mut block.entry(name).or_insert(bound).binding;
        let is_same = match (*known, binding) {
            (Binding::Type(one), Binding::Type(other))
            | (Binding::Value(one), Binding::Value(other)) => {
                node_text(one, source) == node_text(other, source)
            }
            _ => false,
        };
        if !is_same {
            *known = Binding::Unknown;
        }
    }

    /// Whether the name stands for a variable of a block around it.
    pub(super) fn is_variable(&self, node: Node<'t>) -> bool {
        let name = node_text(node, self.source);
        let bound = self.blocks.iter().rev().find_map(|block| block.get(name));
        let Some(bound) = bound.filter(|bound| !bound.may_be_function) else {
            return false;
        };
        let at = node.start_byte();
        // In `let total = total()`, the second one is not the variable.
        let value = bound.value.map(|value| value.byte_range());
        if at < bound.name.start_byte() || value.is_some_and(|value| value.contains(&at)) {
            return false;
        }
        let is_call = || self.syntax.arguments(&self.place(node)).is_some();
        !(self.syntax.traits().calls_past_variables && is_call())
    }

    /// Note the variables of the file, which its module may have in place of functions.
    pub(super) fn name_variables(&mut self) {
        let variables = self.blocks.first().into_iter().flatten();
        let variables = variables.filter(|(_, bound)| !bound.may_be_function);
        let variables = variables.map(|(name, _)| (*name).to_string());
        self.facts.module.others.extend(variables);
    }

    /// Drop the uses of variables, unless the file has a function of the same name, as with
    /// `total = None` before a `def`.
    pub(super) fn drop_variables(&mut self) {
        let functions = self.facts.functions.iter();
        let functions = functions.filter(|it| it.member_of.is_none());
        let functions: HashSet<&str> = functions.map(|it| it.declaration.name.as_str()).collect();
        let uses = &mut self.facts.uses;
        let mut of_variables = self.of_variables.iter().peekable();
        let mut number = 0;
        uses.retain(|named| {
            let is_variable = of_variables.next_if(|it| **it == number).is_some();
            number += 1;
            !is_variable || functions.contains(named.text.as_str())
        });
    }
}

pub(super) fn binding(variable: Variable<'_>) -> Binding<'_> {
    match (variable.ty, variable.value) {
        (Some(ty), _) => Binding::Type(ty),
        (None, Some(value)) => Binding::Value(value),
        (None, None) => Binding::Unknown,
    }
}
