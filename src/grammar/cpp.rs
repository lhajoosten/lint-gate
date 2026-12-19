use super::{ANONYMOUS, Decision, Scope, binding, operator_is, scope};
use tree_sitter::Node;

pub(super) fn callable(node: Node<'_>, source: &str) -> Option<Scope> {
    match node.kind() {
        "function_definition" if body(node).is_some() => {
            let declarator = node.child_by_field_name("declarator")?;
            Some(scope("function", &signature(node, declarator, source)))
        }
        "lambda_expression" => Some(scope("lambda", binding(node, source).unwrap_or(ANONYMOUS))),
        _ => None,
    }
}

pub(super) fn container(node: Node<'_>, source: &str) -> Option<Scope> {
    if !matches!(
        node.kind(),
        "namespace_definition" | "class_specifier" | "struct_specifier" | "union_specifier"
    ) || node.child_by_field_name("body").is_none()
    {
        return None;
    }
    let name = node
        .child_by_field_name("name")
        .map_or_else(|| ANONYMOUS.to_owned(), |name| spelling(name, source));
    Some(scope(node.kind(), &name))
}

// A source-level signature distinguishes overloads without resolving types or
// depending on the declaration's position, indentation or comments.
fn signature(node: Node<'_>, declarator: Node<'_>, source: &str) -> String {
    let mut parts = vec![spelling(declarator, source)];
    let mut parent = node.parent();
    while let Some(template) = parent.filter(|parent| parent.kind() == "template_declaration") {
        let mut cursor = template.walk();
        let header = template
            .named_children(&mut cursor)
            .filter(|child| matches!(child.kind(), "template_parameter_list" | "requires_clause"))
            .map(|child| spelling(child, source))
            .collect::<Vec<_>>()
            .join(" ");
        parts.push(format!("template {header}"));
        parent = template.parent();
    }
    parts.reverse();
    parts.join(" ")
}

fn spelling(node: Node<'_>, source: &str) -> String {
    let mut tokens = Vec::new();
    let mut cursor = node.walk();
    loop {
        let current = cursor.node();
        if !current.is_extra() {
            if cursor.goto_first_child() {
                continue;
            }
            tokens.push(&source[current.byte_range()]);
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return tokens.join(" ");
            }
        }
    }
}

pub(super) fn body(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("body").or_else(|| {
        // Constructor function-try-blocks have an unnamed try_statement child.
        node.named_children(&mut node.walk())
            .find(|child| child.kind() == "try_statement")
    })
}

pub(super) fn parameter_count(node: Node<'_>, source: &str) -> u64 {
    let Some(parameters) = parameters(node) else {
        return 0;
    };
    parameters
        .named_children(&mut parameters.walk())
        .filter(|child| {
            matches!(
                child.kind(),
                "parameter_declaration"
                    | "optional_parameter_declaration"
                    | "variadic_parameter_declaration"
            )
        })
        .filter(|child| !void_parameter(*child, source))
        .count() as u64
}

fn void_parameter(node: Node<'_>, source: &str) -> bool {
    node.kind() == "parameter_declaration"
        && node.child_by_field_name("declarator").is_none()
        && node
            .child_by_field_name("type")
            .is_some_and(|ty| &source[ty.byte_range()] == "void")
}

// Follow the declarator chain to the parameter list nearest the callable's
// name. An outer function declarator may describe a returned function pointer.
fn parameters(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node.child_by_field_name("declarator");
    let mut parameters = None;
    while let Some(declarator) = current {
        if let Some(list) = declarator.child_by_field_name("parameters") {
            parameters = Some(list);
        }
        current = inner_declarator(declarator);
    }
    parameters
}

fn inner_declarator(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "qualified_identifier" => node.child_by_field_name("name"),
        "parenthesized_declarator"
        | "attributed_declarator"
        | "reference_declarator"
        | "abstract_parenthesized_declarator"
        | "abstract_reference_declarator" => node
            .named_children(&mut node.walk())
            .find(|child| !child.is_extra() && child.kind() != "ms_call_modifier"),
        _ => node.child_by_field_name("declarator"),
    }
}

pub(super) fn decision(node: Node<'_>) -> Option<Decision> {
    use Decision::*;
    match node.kind() {
        "if_statement" | "conditional_expression" | "catch_clause" | "seh_except_clause" => {
            Some(Branch)
        }
        "case_statement" if node.child_by_field_name("value").is_some() => Some(Branch),
        "for_statement" | "for_range_loop" | "while_statement" | "do_statement" => Some(Loop),
        // The grammar maps preprocessor binary expressions to the same public kind.
        "binary_expression" | "fold_expression"
            if operator_is(node, &["&&", "||", "and", "or"])
                && node.grammar_id() == node.kind_id() =>
        {
            Some(ShortCircuit)
        }
        _ => None,
    }
}
