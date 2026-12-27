//! The functions, types, and names of one file.

mod blocks;
mod expressions;
mod leaves;
mod modules;

use super::declared::TypeKind;
use super::file_facts::{Expression, Field, FileFacts, FunctionRead};
use super::names::Written;
use super::syntax::{Place, UsageSyntax};
use super::words::words_left_out;
use crate::functions::{owners, Scope};
use crate::metrics::is_comment_node;
use crate::ts::node_text;
use archmonitor_plugin_api::{FunctionDeclaration, SourceFile};
use blocks::{binding, Bound};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

pub(super) struct Reader<'t, 's, S> {
    syntax: &'s S,
    source: &'s str,
    file: &'s SourceFile,
    has_error: bool,
    around: Vec<Node<'t>>,
    /// The variables of the blocks around the current node.
    blocks: Vec<HashMap<&'s str, Bound<'t>>>,
    context: usize,
    /// Where the names of declarations start, which are no uses.
    declared: HashSet<usize>,
    /// What is known about each node that is an expression.
    known: HashMap<usize, usize>,
    /// The numbers of the uses that stand for a variable.
    of_variables: Vec<usize>,
    facts: FileFacts,
}

/// What changes on the way into a node.
#[derive(Clone, Copy)]
struct Inside<'a> {
    scope: &'a Scope,
    in_test: bool,
    /// The kind of the type that the node is in, unless a function of it is around the node.
    in_type: Option<TypeKind>,
    /// Whether the grammar could not read the code around the node.
    in_error: bool,
}

/// Read a file. `None` if the grammar cannot.
pub(super) fn read_file(
    syntax: &impl UsageSyntax,
    index: usize,
    file: &SourceFile,
) -> Option<FileFacts> {
    let (source, tree) = syntax.parse(file)?;
    let mut reader = Reader {
        syntax,
        source: &source,
        file,
        has_error: tree.root_node().has_error(),
        around: Vec::new(),
        blocks: Vec::new(),
        context: 0,
        declared: HashSet::new(),
        known: HashMap::new(),
        of_variables: Vec::new(),
        facts: FileFacts {
            index,
            expressions: vec![Expression::Unknown],
            contexts: vec![Vec::new()],
            ..FileFacts::default()
        },
    };
    reader.facts.module.path = syntax.module(file, tree.root_node());
    let inside = Inside {
        scope: &Scope::default(),
        in_test: false,
        in_type: None,
        in_error: false,
    };
    reader.open_block(tree.root_node());
    reader.visit(tree.root_node(), inside);
    reader.name_variables();
    reader.drop_variables();
    let mut facts = reader.facts;
    facts.words.extend(words_left_out(&file.contents, &source));
    Some(facts)
}

impl<'t, 's, S: UsageSyntax> Reader<'t, 's, S> {
    fn place(&self, node: Node<'t>) -> Place<'t, '_> {
        Place {
            node,
            around: &self.around,
            source: self.source,
            file: self.file,
        }
    }

    fn visit(&mut self, node: Node<'t>, inside: Inside<'_>) {
        if is_comment_node(node) {
            return;
        }
        if node.child_count() == 0 {
            self.read_leaf(node, inside);
            return;
        }
        let (context, blocks) = (self.context, self.blocks.len());
        let mut in_type = inside.in_type;
        for ty in self.syntax.types(&self.place(node)) {
            if ty.kind != TypeKind::Alias {
                self.enter_type(ty.name.clone());
                in_type = Some(ty.kind);
            }
            self.facts.types.push(ty);
        }
        if node.is_error() {
            self.read_skipped(node);
        }
        self.read_imports(node, inside.scope);
        let is_function = self.read_function(node, inside);
        if is_function {
            in_type = None;
        } else if matches!(node.kind(), "declaration" | "function_definition") {
            self.enter_unnamed(node, in_type.is_some());
        }
        if self.syntax.traits().rebinds_this.contains(&node.kind()) {
            self.enter_type(String::new());
        }
        if self.syntax.is_block(node.kind()) {
            self.open_block(node);
        }
        self.read_fields(node);

        let inner = inside.scope.inside(node, self.source, is_function);
        self.around.push(node);
        for (child, gated) in self.syntax.children(node, self.source) {
            let inside = Inside {
                scope: inner.as_ref().unwrap_or(inside.scope),
                in_test: inside.in_test || gated,
                in_type,
                in_error: inside.in_error || node.is_error(),
            };
            self.visit(child, inside);
        }
        self.around.pop();
        self.blocks.truncate(blocks);
        self.context = context;
    }

    fn enter_type(&mut self, name: String) {
        let mut types = self.facts.contexts[self.context].clone();
        types.push(name);
        self.context = self.facts.contexts.len();
        self.facts.contexts.push(types);
    }

    /// Take over the function that the node declares, if it does.
    fn read_function(&mut self, node: Node<'t>, inside: Inside<'_>) -> bool {
        let Some(function) = self.syntax.function(&self.place(node)) else {
            return false;
        };
        let name = function.name;
        // `#total` of a JavaScript class.
        let text = node_text(name, self.source).trim_start_matches('#');
        self.declared.insert(name.start_byte());
        // The type that a function outside of it names, as in Go, Kotlin, and C++.
        let owners = owners(node, self.source, function.is_extension);
        for owner in &owners {
            self.enter_type(short_name(owner).to_string());
        }
        let owner = owners.last().map(|owner| short_name(owner).to_string());
        let around = self.facts.contexts[self.context].last();
        let traits = self.syntax.traits();
        let declaration = FunctionDeclaration {
            owner: inside.scope.path_for(node, self.source, traits.separator),
            needs_package: traits.has_named_packages,
            separator: traits.separator,
            name: text.trim_matches('`').to_string(),
            parameters: function.parameters,
            arguments: function.arguments,
            file: self.facts.index,
            name_start: name.end_byte() - text.len(),
            range: node.byte_range(),
            in_test: inside.in_test,
            is_entry_point: function.is_entry_point,
            is_open: inside.in_type == Some(TypeKind::Open),
            ..FunctionDeclaration::default()
        };
        let member_of = match owner {
            Some(_) if function.is_extension => None,
            Some(owner) => Some(owner),
            None => around.filter(|_| inside.in_type.is_some()).cloned(),
        };
        let returns = function.returns;
        let mut module = self.facts.module.path.clone();
        // The code around `fun Cart.total()` is only the type that it adds to.
        let around = declaration.owner.as_deref();
        let around = around.filter(|_| !function.is_extension).into_iter();
        let around = around.flat_map(|around| around.split(traits.separator));
        module.extend(around.map(str::to_string));
        self.facts.functions.push(FunctionRead {
            declaration,
            member_of,
            module,
            returns: returns.map_or(Written::Unknown, |ty| self.syntax.written(ty, self.source)),
            is_extension: function.is_extension,
            is_prototype: function.is_prototype,
            overrides: function.overrides,
        });
        true
    }

    /// Enter the type of a C++ constructor or operator, or of `int Shop::count = total();`,
    /// which `UsageSyntax::function` leaves out.
    fn enter_unnamed(&mut self, node: Node<'t>, is_in_type: bool) {
        let owners = owners(node, self.source, false);
        for owner in &owners {
            self.enter_type(short_name(owner).to_string());
        }
        // `TEST_F(Shop, adds) { … }` is in a type, too, but only the macro knows in which.
        if owners.is_empty() && !is_in_type && node.kind() == "function_definition" {
            self.enter_type(String::new());
        }
    }

    fn read_fields(&mut self, node: Node<'t>) {
        for variable in self.syntax.variables(&self.place(node)) {
            let owner = self.facts.contexts[self.context].last().cloned();
            if let Some(owner) = owner.filter(|_| variable.is_field) {
                let expression = self.bound(binding(variable), self.blocks.len());
                self.facts.fields.push(Field {
                    owner,
                    name: node_text(variable.name, self.source).to_string(),
                    expression,
                });
            }
        }
    }
}

/// `Cart` of `shop::Cart<T>`.
fn short_name(ty: &str) -> &str {
    let end = ty.find(['<', '[', '(', '?']).unwrap_or(ty.len());
    let plain = ty[..end].trim_start_matches(['&', '*']);
    plain.rsplit(['.', ':']).next().unwrap_or(plain)
}
