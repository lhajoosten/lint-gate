use serde::{Deserialize, Serialize};
use tree_sitter::{Language as Grammar, Node, Parser, Tree};

mod cpp;

pub const ANONYMOUS: &str = "<anonymous>";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust,
    Typescript,
    Tsx,
    Python,
    Cpp,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub kind: String,
    pub name: String,
}

#[derive(Clone, Copy)]
pub enum Decision {
    Branch,
    Loop,
    ShortCircuit,
    Guard,
    ConditionalExit,
    OptionalAccess,
    DefaultValue,
}

impl Language {
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" => Some(Self::Typescript),
            "tsx" => Some(Self::Tsx),
            "py" | "pyi" => Some(Self::Python),
            "cpp" | "cc" | "cxx" | "C" | "hpp" | "hh" | "hxx" | "h" => Some(Self::Cpp),
            _ => None,
        }
    }

    pub fn grammar(self) -> Grammar {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Typescript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
        }
    }

    pub fn parse(self, parser: &mut Parser, source: &str) -> Option<Tree> {
        if self == Self::Cpp {
            cpp::parse(parser, source)
        } else {
            parser.parse(source, None)
        }
    }

    pub fn callable(self, node: Node<'_>, source: &str) -> Option<Scope> {
        if self == Self::Cpp {
            return cpp::callable(node, source);
        }
        let kind = callable_kind(self, node)?;
        let name = field(node, "name", source)
            .or_else(|| binding(node, source))
            .unwrap_or(ANONYMOUS);
        Some(scope(kind, name))
    }

    pub fn container(self, node: Node<'_>, source: &str) -> Option<Scope> {
        match (self, node.kind()) {
            (Self::Cpp, _) => cpp::container(node, source),
            (Self::Rust, "impl_item") => {
                let target = field(node, "type", source)?;
                let name = match field(node, "trait", source) {
                    Some(trait_name) => format!("{trait_name} for {target}"),
                    None => target.to_owned(),
                };
                Some(scope("impl", &name))
            }
            (Self::Rust, "mod_item" | "trait_item" | "const_item" | "static_item")
            | (Self::Python, "class_definition")
            | (
                Self::Typescript | Self::Tsx,
                "class_declaration" | "abstract_class_declaration" | "internal_module",
            ) => Some(scope(node.kind(), field(node, "name", source)?)),
            (Self::Typescript | Self::Tsx, "class" | "object") if node.is_named() => Some(scope(
                node.kind(),
                field(node, "name", source)
                    .or_else(|| binding(node, source))
                    .unwrap_or(ANONYMOUS),
            )),
            _ => None,
        }
    }

    pub fn body(self, node: Node<'_>) -> Option<Node<'_>> {
        if self == Self::Cpp {
            cpp::body(node)
        } else {
            node.child_by_field_name("body")
        }
    }

    pub fn lambda_captures(self, node: Node<'_>) -> Option<Node<'_>> {
        if self == Self::Cpp && node.kind() == "lambda_expression" {
            node.child_by_field_name("captures")
        } else {
            None
        }
    }

    pub fn parameter_count(self, node: Node<'_>, source: &str) -> u64 {
        if self == Self::Cpp {
            cpp::parameter_count(node, source)
        } else {
            parameter_count(node)
        }
    }

    pub fn boolean_parameter_count(self, node: Node<'_>, source: &str) -> u64 {
        if self == Self::Cpp {
            cpp::boolean_parameter_count(node, source)
        } else {
            0
        }
    }

    pub fn macro_replacement<'a>(self, node: Node<'_>, source: &'a str) -> Option<&'a str> {
        if self == Self::Cpp {
            cpp::macro_replacement(node, source)
        } else {
            None
        }
    }

    pub fn conditional_scope(self, node: Node<'_>, source: &str) -> Option<Scope> {
        if self == Self::Cpp {
            cpp::conditional_scope(node, source)
        } else {
            None
        }
    }

    pub fn conditional_decision(self, node: Node<'_>) -> Option<Decision> {
        if self == Self::Cpp {
            cpp::conditional_decision(node)
        } else {
            None
        }
    }

    pub fn modified_decision(self, node: Node<'_>) -> Option<Decision> {
        match (self, node.kind()) {
            (Self::Cpp, "switch_statement") => Some(Decision::Branch),
            (Self::Cpp, "case_statement") => None,
            (Self::Cpp, _) => self.decision(node),
            _ => None,
        }
    }

    pub fn decision(self, node: Node<'_>) -> Option<Decision> {
        match self {
            Self::Rust => rust_decision(node),
            Self::Python => python_decision(node),
            Self::Cpp => cpp::decision(node),
            Self::Typescript | Self::Tsx => typescript_decision(node),
        }
    }
}

fn parameter_count(node: Node<'_>) -> u64 {
    let Some(parameters) = node.child_by_field_name("parameters") else {
        return u64::from(node.child_by_field_name("parameter").is_some());
    };
    parameters
        .named_children(&mut parameters.walk())
        .filter(|item| !item.is_extra())
        .filter(|item| {
            !matches!(
                item.kind(),
                "positional_separator" | "keyword_separator" | "attributes" | "attribute_item"
            )
        })
        .filter(|item| {
            item.child_by_field_name("pattern")
                .is_none_or(|pattern| pattern.kind() != "this")
        })
        .count() as u64
}

fn callable_kind(language: Language, node: Node<'_>) -> Option<&'static str> {
    match (language, node.kind()) {
        (Language::Rust, "function_item") | (Language::Python, "function_definition") => {
            Some("function")
        }
        (Language::Rust, "closure_expression") => Some("closure"),
        (Language::Python, "lambda") => Some("lambda"),
        (Language::Typescript | Language::Tsx, "function_declaration" | "function_expression") => {
            Some("function")
        }
        (
            Language::Typescript | Language::Tsx,
            "generator_function" | "generator_function_declaration",
        ) => Some("generator"),
        (Language::Typescript | Language::Tsx, "arrow_function") => Some("arrow"),
        (Language::Typescript | Language::Tsx, "method_definition") => Some(method_kind(node)),
        _ => None,
    }
}

fn method_kind(node: Node<'_>) -> &'static str {
    if has_child(node, "get") {
        "getter"
    } else if has_child(node, "set") {
        "setter"
    } else {
        "method"
    }
}

fn rust_decision(node: Node<'_>) -> Option<Decision> {
    use Decision::*;
    match node.kind() {
        "if_expression" | "match_arm" => Some(Branch),
        "for_expression" | "while_expression" | "loop_expression" => Some(Loop),
        "match_pattern" if node.child_by_field_name("condition").is_some() => Some(Guard),
        "try_expression" => Some(ConditionalExit),
        "let_declaration" if node.child_by_field_name("alternative").is_some() => {
            Some(ConditionalExit)
        }
        _ => rust_short_circuit(node),
    }
}

fn rust_short_circuit(node: Node<'_>) -> Option<Decision> {
    use Decision::ShortCircuit;
    match node.kind() {
        "binary_expression" if operator_is(node, &["&&", "||"]) => Some(ShortCircuit),
        "&&" if node
            .parent()
            .is_some_and(|parent| parent.kind() == "let_chain") =>
        {
            Some(ShortCircuit)
        }
        _ => None,
    }
}

fn python_decision(node: Node<'_>) -> Option<Decision> {
    use Decision::*;
    match node.kind() {
        "if_statement"
        | "elif_clause"
        | "except_clause"
        | "case_clause"
        | "conditional_expression" => Some(Branch),
        "if_clause"
            if node
                .parent()
                .is_some_and(|parent| parent.kind() == "case_clause") =>
        {
            Some(Guard)
        }
        "if_clause" => Some(Branch),
        "for_statement" | "while_statement" | "for_in_clause" => Some(Loop),
        "boolean_operator" => Some(ShortCircuit),
        _ => None,
    }
}

fn typescript_decision(node: Node<'_>) -> Option<Decision> {
    use Decision::*;
    match node.kind() {
        "if_statement" | "switch_case" | "catch_clause" | "ternary_expression" => Some(Branch),
        "for_statement" | "for_in_statement" | "while_statement" | "do_statement" => Some(Loop),
        "optional_chain" => Some(OptionalAccess),
        "?." if node
            .parent()
            .is_some_and(|parent| parent.kind() == "call_expression") =>
        {
            Some(OptionalAccess)
        }
        "assignment_pattern" | "object_assignment_pattern" => Some(DefaultValue),
        "required_parameter" | "optional_parameter"
            if node.child_by_field_name("value").is_some() =>
        {
            Some(DefaultValue)
        }
        "binary_expression" | "augmented_assignment_expression"
            if operator_is(node, &["&&", "||", "??", "&&=", "||=", "??="]) =>
        {
            Some(ShortCircuit)
        }
        _ => None,
    }
}

fn scope(kind: &str, name: &str) -> Scope {
    Scope {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn field<'a>(node: Node<'_>, name: &str, source: &'a str) -> Option<&'a str> {
    source.get(node.child_by_field_name(name)?.byte_range())
}

fn binding<'a>(mut node: Node<'_>, source: &'a str) -> Option<&'a str> {
    while let Some(parent) = node.parent() {
        let (value, name) = match parent.kind() {
            "parenthesized_expression" | "as_expression" | "satisfies_expression" => {
                node = parent;
                continue;
            }
            "return_statement" | "return_expression" => return Some("<return>"),
            "variable_declarator" => ("value", "name"),
            "init_declarator" => ("value", "declarator"),
            "let_declaration" => ("value", "pattern"),
            "assignment" | "assignment_expression" => ("right", "left"),
            "pair" => ("value", "key"),
            "public_field_definition" => ("value", "name"),
            _ => return None,
        };
        if parent.child_by_field_name(value) == Some(node) {
            return field(parent, name, source);
        }
        return None;
    }
    None
}

fn has_child(node: Node<'_>, kind: &str) -> bool {
    node.children(&mut node.walk())
        .any(|child| child.kind() == kind)
}

fn operator_is(node: Node<'_>, operators: &[&str]) -> bool {
    node.child_by_field_name("operator")
        .is_some_and(|operator| operators.contains(&operator.kind()))
}
