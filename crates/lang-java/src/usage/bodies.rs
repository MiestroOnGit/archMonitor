//! The uses in one Java file, from the bodies of its methods and the rest of its code.

mod calls;
mod names;

use super::class_table::Ty;
use super::declare::{body_of, is_anonymous_class, Unit};
use super::project::Project;
use super::types::{parameters, type_parameters, with_dimensions, written_type};
use crate::syntax::{is_type_declaration, named_children};
use archmonitor_plugin_api::NameUse;
use extract_common::node_text;
use extract_common::usage::{names_in_text, words_in};
use names::Scopes;
use tree_sitter::Node;

pub(super) fn uses(project: &Project, unit: &Unit, source: &str, root: Node<'_>) -> Vec<NameUse> {
    let mut reader = Bodies {
        project,
        unit,
        source,
        class: None,
        scopes: Scopes::default(),
        uses: Vec::new(),
    };
    reader.visit(root);
    if root.has_error() {
        // Nobody knows what the code means that the grammar left out.
        reader.uses.extend(words_in(source, 0));
    }
    reader.uses
}

struct Bodies<'a> {
    project: &'a Project,
    unit: &'a Unit,
    source: &'a str,
    /// The type around the code.
    class: Option<usize>,
    scopes: Scopes,
    uses: Vec<NameUse>,
}

impl Bodies<'_> {
    /// Read a node and all below it. The type of its value, if it is an expression.
    fn visit(&mut self, node: Node<'_>) -> Ty {
        match node.kind() {
            kind if is_type_declaration(kind) => self.visit_type(node, node),
            "string_literal" => {
                self.visit_text(node);
                Ty::Text
            }
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal" => Ty::Number,
            "true" | "false" => Ty::Truth,
            "class_literal" => Ty::Outside,
            "this" => self.class.map_or(Ty::Unknown, Ty::Project),
            "super" => self.type_of_super(),
            "identifier" => self.type_of_name(node),
            "field_access" => self.visit_field(node),
            "method_invocation" => self.visit_call(node),
            "method_reference" => self.visit_reference(node),
            "object_creation_expression" => self.visit_creation(node),
            kind if kind.ends_with("_expression") || kind == "array_access" => {
                self.visit_operator(node)
            }
            _ => self.visit_statement(node),
        }
    }

    fn visit_children(&mut self, node: Node<'_>) {
        for child in named_children(node) {
            self.visit(child);
        }
    }

    fn visit_field_of(&mut self, node: Node<'_>, field: &str) -> Ty {
        let child = node.child_by_field_name(field);
        child.map_or(Ty::Unknown, |child| self.visit(child))
    }

    /// Read `body` as code of the type that `node` declares.
    fn visit_type(&mut self, node: Node<'_>, body: Node<'_>) -> Ty {
        let class = self.project.type_at(self.unit.file, node.start_byte());
        let around = self.class;
        self.class = class.or(around);
        self.in_scope(Vec::new(), |reader| reader.visit_children(body));
        self.class = around;
        Ty::Unknown
    }

    fn visit_creation(&mut self, node: Node<'_>) -> Ty {
        let body = is_anonymous_class(node).then(|| body_of(node)).flatten();
        for child in named_children(node) {
            if Some(child) != body {
                self.visit(child);
            }
        }
        if let Some(body) = body {
            self.visit_type(node, body);
            // It may have methods that its supertype lacks.
            let class = self.project.type_at(self.unit.file, node.start_byte());
            return class.map_or(Ty::Unknown, Ty::Project);
        }
        self.type_in(node, "type")
    }

    fn visit_statement(&mut self, node: Node<'_>) -> Ty {
        match node.kind() {
            "method_declaration" | "constructor_declaration" => {
                let own = type_parameters(node, self.source);
                self.in_scope(own, |reader| {
                    reader.bind_parameters(node);
                    reader.visit_children(node);
                });
            }
            "block"
            | "constructor_body"
            | "for_statement"
            | "try_with_resources_statement"
            | "catch_clause"
            | "switch_block_statement_group"
            | "switch_rule" => {
                self.in_scope(Vec::new(), |reader| reader.visit_children(node));
            }
            "enhanced_for_statement" => self.in_scope(Vec::new(), |reader| reader.visit_loop(node)),
            "local_variable_declaration" => self.visit_variables(node),
            "resource" => self.visit_resource(node),
            "catch_formal_parameter" => self.bind_caught(node),
            "type_pattern" | "record_pattern_component" => self.bind_pattern(node),
            // The name of a variable or a type is no use of a function.
            "variable_declarator" | "enum_constant" | "field_declaration" | "annotation" => {
                self.visit_values(node);
            }
            "formal_parameters" | "import_declaration" | "package_declaration" => {}
            _ => self.visit_children(node),
        }
        Ty::Unknown
    }

    fn visit_values(&mut self, node: Node<'_>) {
        let name = node.child_by_field_name("name");
        if let Some(body) = body_of(node).filter(|_| node.kind() == "enum_constant") {
            self.visit_type(node, body);
        }
        for child in named_children(node) {
            if Some(child) != name && child.kind() != "class_body" {
                self.visit(child);
            }
        }
    }

    fn visit_text(&mut self, node: Node<'_>) {
        let text = node_text(node, self.source);
        self.uses.extend(names_in_text(text, node.start_byte()));
        // The expressions of a string template.
        for part in named_children(node) {
            if part.kind() == "string_interpolation" {
                self.visit_children(part);
            }
        }
    }

    fn visit_operator(&mut self, node: Node<'_>) -> Ty {
        match node.kind() {
            "parenthesized_expression" => {
                let inner = named_children(node).into_iter();
                inner
                    .map(|child| self.visit(child))
                    .last()
                    .unwrap_or_default()
            }
            "lambda_expression" => {
                self.in_scope(Vec::new(), |reader| {
                    reader.bind_parameters(node);
                    reader.visit_field_of(node, "body");
                });
                Ty::Unknown
            }
            "binary_expression" => {
                let left = self.visit_field_of(node, "left");
                let right = self.visit_field_of(node, "right");
                let operator = node.child_by_field_name("operator");
                combined(operator.map_or("", |it| it.kind()), left, right)
            }
            "assignment_expression" => {
                let left = self.visit_field_of(node, "left");
                self.visit_field_of(node, "right");
                left
            }
            "ternary_expression" => {
                self.visit_field_of(node, "condition");
                let one = self.visit_field_of(node, "consequence");
                let other = self.visit_field_of(node, "alternative");
                if one == other {
                    one
                } else {
                    Ty::Unknown
                }
            }
            "cast_expression" => {
                self.visit_field_of(node, "value");
                self.type_in(node, "type")
            }
            "array_access" => {
                self.visit_field_of(node, "index");
                match self.visit_field_of(node, "array") {
                    Ty::Array(element) => *element,
                    _ => Ty::Unknown,
                }
            }
            "array_creation_expression" => {
                self.visit_children(node);
                Ty::Array(Box::new(self.type_in(node, "type")))
            }
            "instanceof_expression" => {
                self.visit_children(node);
                if let Some(name) = node.child_by_field_name("name") {
                    let ty = self.type_in(node, "right");
                    self.bind(name, ty);
                }
                Ty::Truth
            }
            "unary_expression" => {
                let ty = self.visit_field_of(node, "operand");
                let is_not = node.child(0).is_some_and(|it| it.kind() == "!");
                if is_not {
                    Ty::Truth
                } else {
                    ty
                }
            }
            _ => {
                self.visit_children(node);
                Ty::Unknown
            }
        }
    }

    fn visit_variables(&mut self, node: Node<'_>) {
        let Some(ty) = node.child_by_field_name("type") else {
            return;
        };
        let mut cursor = node.walk();
        for variable in node.children_by_field_name("declarator", &mut cursor) {
            let value = self.visit_field_of(variable, "value");
            let Some(name) = variable.child_by_field_name("name") else {
                continue;
            };
            let declared = self.declared(ty, variable, value);
            self.bind(name, declared);
        }
    }

    /// The type of a variable that `ty` declares, which may be `var`.
    fn declared(&self, ty: Node<'_>, variable: Node<'_>, value: Ty) -> Ty {
        match node_text(ty, self.source) {
            "var" => value,
            _ => self.resolve(&with_dimensions(ty, variable, self.source)),
        }
    }

    fn visit_resource(&mut self, node: Node<'_>) {
        let name = node.child_by_field_name("name");
        let ty = node.child_by_field_name("type");
        let (Some(name), Some(ty)) = (name, ty) else {
            return self.visit_children(node);
        };
        let value = self.visit_field_of(node, "value");
        let declared = self.declared(ty, node, value);
        self.bind(name, declared);
    }

    fn visit_loop(&mut self, node: Node<'_>) {
        let element = match self.visit_field_of(node, "value") {
            Ty::Array(element) => *element,
            _ => Ty::Unknown,
        };
        let name = node.child_by_field_name("name");
        let ty = node.child_by_field_name("type");
        if let (Some(name), Some(ty)) = (name, ty) {
            let declared = self.declared(ty, node, element);
            self.bind(name, declared);
        }
        self.visit_field_of(node, "body");
    }

    fn bind_parameters(&mut self, function: Node<'_>) {
        let Some(list) = function.child_by_field_name("parameters") else {
            return;
        };
        match list.kind() {
            "identifier" => self.bind(list, Ty::Unknown),
            "inferred_parameters" => {
                for name in named_children(list) {
                    self.bind(name, Ty::Unknown);
                }
            }
            _ => {
                for parameter in parameters(list, self.source) {
                    let ty = self.resolve(&parameter.ty);
                    self.scopes.bind(parameter.name, ty);
                }
            }
        }
    }

    fn bind_caught(&mut self, node: Node<'_>) {
        let mut parts = named_children(node).into_iter();
        let types = parts.find(|part| part.kind() == "catch_type");
        let types = types.map(named_children).unwrap_or_default();
        let ty = match types.as_slice() {
            [ty] => self.resolve(&written_type(*ty, self.source)),
            _ => Ty::Unknown,
        };
        if let Some(name) = node.child_by_field_name("name") {
            self.bind(name, ty);
        }
    }

    /// `Cart cart` in a pattern.
    fn bind_pattern(&mut self, node: Node<'_>) {
        self.visit_children(node);
        if let [.., ty, name] = named_children(node).as_slice() {
            if name.kind() == "identifier" {
                let ty = self.resolve(&written_type(*ty, self.source));
                self.bind(*name, ty);
            }
        }
    }

    fn bind(&mut self, name: Node<'_>, ty: Ty) {
        let name = node_text(name, self.source).to_string();
        self.scopes.bind(name, ty);
    }

    /// Read code whose variables end with it. `type_parameters` are those it declares.
    fn in_scope(&mut self, type_parameters: Vec<String>, read: impl FnOnce(&mut Self)) {
        self.scopes.open(type_parameters);
        read(self);
        self.scopes.close();
    }
}

/// The type of `left operator right`.
fn combined(operator: &str, left: Ty, right: Ty) -> Ty {
    match operator {
        "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Ty::Truth,
        "+" if left == Ty::Text || right == Ty::Text => Ty::Text,
        "+" | "&" | "|" | "^" if left != right => Ty::Unknown,
        "+" | "&" | "|" | "^" => left,
        _ => Ty::Number,
    }
}
