//! What the code tells about the type of an expression.

use super::blocks::Binding;
use super::Reader;
use crate::ts::node_text;
use crate::usage::file_facts::Expression;
use crate::usage::names::Value;
use crate::usage::syntax::UsageSyntax;
use tree_sitter::Node;

const UNKNOWN: usize = 0;

impl<'t, S: UsageSyntax> Reader<'t, '_, S> {
    /// The number of what is known about an expression that sees this many blocks.
    pub(super) fn expression(&mut self, node: Node<'t>, blocks: usize) -> usize {
        if let Some(known) = self.known.get(&node.id()) {
            return *known;
        }
        // For a variable whose value needs the variable.
        self.known.insert(node.id(), UNKNOWN);
        let text = |node| node_text(node, self.source).to_string();
        let found = match self.syntax.value(node, self.source) {
            Value::This => self.add(Expression::This(self.context)),
            Value::Name(name) => self.name(name, blocks),
            Value::Member(receiver, name) => {
                let name = text(name);
                let module = self.imported_module(receiver);
                let receiver = self.expression(receiver, blocks);
                self.add(Expression::Member(receiver, name, module))
            }
            Value::Call(callee) => {
                let callee = self.expression(callee, blocks);
                self.add(Expression::Call(callee))
            }
            Value::Of(ty) => self.bound(Binding::Type(ty), blocks),
            Value::Same(inner) => self.expression(inner, blocks),
            Value::Outside => self.add(Expression::Outside),
            Value::Unknown => UNKNOWN,
        };
        self.known.insert(node.id(), found);
        found
    }

    fn name(&mut self, node: Node<'t>, blocks: usize) -> usize {
        let name = node_text(node, self.source);
        let mut around = self.blocks[..blocks].iter().enumerate().rev();
        let bound = around.find_map(|(at, block)| Some((at, *block.get(name)?)));
        match bound {
            Some((at, bound)) => self.bound(bound.binding, at + 1),
            None => self.add(Expression::Name {
                name: name.to_string(),
                context: self.context,
                at: node.start_byte(),
            }),
        }
    }

    pub(super) fn bound(&mut self, binding: Binding<'t>, blocks: usize) -> usize {
        match binding {
            Binding::Type(ty) => {
                let written = self.syntax.written(ty, self.source);
                self.add(Expression::Of(written, self.context))
            }
            Binding::Value(value) => self.expression(value, blocks),
            Binding::Unknown => UNKNOWN,
        }
    }

    fn add(&mut self, expression: Expression) -> usize {
        self.facts.expressions.push(expression);
        self.facts.expressions.len() - 1
    }
}
