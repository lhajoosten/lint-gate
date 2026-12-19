use super::{ANONYMOUS, Decision, Scope, binding, operator_is, scope};
use tree_sitter::{Node, Parser, Tree};

// The pinned grammar recognizes Microsoft calling conventions on free functions
// but can reject the same reserved keywords in member declarations. The
// grammar can also split a macro replacement at a block comment. Retry only
// recognized error shapes, replacing tokens with spaces at their original offsets.
pub(super) fn parse(parser: &mut Parser, source: &str) -> Option<Tree> {
    let mut tree = parser.parse(source, None)?;
    let mut normalized = None;
    // A malformed macro parse can hide the next definition. Reparse only when
    // recovery masks new bytes, then look for any newly exposed definitions.
    while let Some(next) = recovery_source(
        tree.root_node(),
        source,
        normalized.as_deref().unwrap_or(source.as_bytes()),
    ) {
        tree = parser.parse(&next, None)?;
        normalized = Some(next);
    }
    Some(tree)
}

fn recovery_source(root: Node<'_>, source: &str, parsed: &[u8]) -> Option<Vec<u8>> {
    let mut ranges = Vec::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if let Some(modifier) = misplaced_calling_modifier(node, source) {
            ranges.push((modifier.byte_range(), false));
        }
        ranges.extend(
            split_macro_replacements(node, source)
                .into_iter()
                .map(|range| (range, true)),
        );
        pending.extend(node.named_children(&mut node.walk()));
    }
    // The parser may interpret text inside a split raw string as another macro
    // or a declaration. Mask the outer replacement once, not its contents again.
    ranges.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let mut normalized = None;
    let mut end = 0;
    for (range, macro_replacement) in ranges {
        if range.start >= end {
            end = range.end;
            mask_range(&mut normalized, parsed, range, macro_replacement);
        }
    }
    normalized
}

fn mask_range(
    normalized: &mut Option<Vec<u8>>,
    parsed: &[u8],
    range: std::ops::Range<usize>,
    macro_replacement: bool,
) {
    let original = &parsed[range.clone()];
    let mut masked: Vec<_> = original
        .iter()
        .map(|&byte| {
            if matches!(byte, b'\n' | b'\r') {
                byte
            } else {
                b' '
            }
        })
        .collect();
    if macro_replacement {
        place_macro_token(&mut masked);
    }
    if masked != original {
        normalized.get_or_insert_with(|| parsed.to_vec())[range].copy_from_slice(&masked);
    }
}

// A nonempty placeholder prevents the grammar from consuming a later directive
// as the value of an empty macro. Keep a space after the macro name and preserve
// the physical line offsets.
fn place_macro_token(masked: &mut [u8]) {
    for line in masked.split_inclusive_mut(|&byte| byte == b'\n') {
        match line.iter().rposition(|&byte| byte == b' ') {
            Some(last) if last > 0 => {
                line[1] = b'0';
                return;
            }
            Some(0) if line.ends_with(b"\n") => line[0] = b'\\',
            Some(0) => {
                line[0] = b'0';
                return;
            }
            _ => {}
        }
    }
}

fn misplaced_calling_modifier<'tree>(node: Node<'tree>, source: &str) -> Option<Node<'tree>> {
    if !node.has_error() {
        return None;
    }
    let modifier = match node.kind() {
        "ERROR" => declaration_modifier(node)?,
        "field_declaration" => split_declaration_modifier(node)?,
        _ => return None,
    };
    matches!(
        source.get(modifier.byte_range())?,
        "__cdecl" | "__clrcall" | "__stdcall" | "__fastcall" | "__thiscall" | "__vectorcall"
    )
    .then_some(modifier)
}

fn declaration_modifier(error: Node<'_>) -> Option<Node<'_>> {
    let declaration = error.parent()?;
    let ty = declaration.child_by_field_name("type")?;
    let declarator = declaration.child_by_field_name("declarator")?;
    (matches!(
        declaration.kind(),
        "field_declaration" | "function_definition"
    ) && ty.end_byte() <= error.start_byte()
        && error.end_byte() <= declarator.start_byte()
        && parameters(declaration).is_some())
    .then_some(error)
}

// The grammar can also split a member at the calling convention token, leaving
// a missing semicolon followed by a typeless function declaration or definition.
fn split_declaration_modifier(declaration: Node<'_>) -> Option<Node<'_>> {
    let modifier = declaration.child_by_field_name("declarator")?;
    declaration.child_by_field_name("type")?;
    let missing_semicolon = declaration
        .children(&mut declaration.walk())
        .any(|child| child.is_missing() && child.kind() == ";");
    let mut next = declaration.next_named_sibling();
    while next.is_some_and(|node| node.is_extra()) {
        next = next?.next_named_sibling();
    }
    let continuation = next?;
    (missing_semicolon
        && matches!(continuation.kind(), "declaration" | "function_definition")
        && continuation.child_by_field_name("type").is_none()
        && parameters(continuation).is_some())
    .then_some(modifier)
}

// The grammar can terminate a preproc_arg early at a block comment. Its
// replacement list is opaque to the C++ syntax scanner; retry these recognized
// definitions with the replacement masked and keep the original text for analysis.
fn split_macro_replacements(node: Node<'_>, source: &str) -> Vec<std::ops::Range<usize>> {
    if matches!(node.kind(), "preproc_def" | "preproc_function_def") {
        return macro_replacement_range(node, source)
            .filter(|range| {
                range.end > node.end_byte()
                    || node
                        .named_children(&mut node.walk())
                        .any(|child| block_comment(child, source))
            })
            .into_iter()
            .collect();
    }
    if !node.is_error() {
        return Vec::new();
    }
    // Error recovery can group consecutive macro definitions in one ERROR node.
    let children: Vec<_> = node.children(&mut node.walk()).collect();
    children
        .split(|child| child.kind() == "#define")
        .skip(1)
        .filter_map(|definition| {
            let range = replacement_after(error_macro_header(definition, source)?, source)?;
            (source[range.clone()].contains('\n')
                || definition.iter().any(|child| block_comment(*child, source)))
            .then_some(range)
        })
        .collect()
}

fn block_comment(node: Node<'_>, source: &str) -> bool {
    node.kind() == "comment" && source[node.byte_range()].starts_with("/*")
}

fn error_macro_header<'tree>(definition: &[Node<'tree>], source: &str) -> Option<Node<'tree>> {
    let mut children = definition.iter().copied().filter(|child| !child.is_extra());
    let name = children
        .next()
        .filter(|child| child.kind() == "identifier")?;
    if let Some(parameters) = children
        .next()
        .filter(|child| child.kind() == "preproc_params")
    {
        Some(parameters)
    } else if source[name.end_byte()..].starts_with('(') {
        None
    } else {
        Some(name)
    }
}

fn macro_replacement_range(node: Node<'_>, source: &str) -> Option<std::ops::Range<usize>> {
    if !matches!(node.kind(), "preproc_def" | "preproc_function_def") {
        return None;
    }
    let header = node
        .child_by_field_name("parameters")
        .or_else(|| node.child_by_field_name("name"))?;
    replacement_after(header, source)
}

fn replacement_after(header: Node<'_>, source: &str) -> Option<std::ops::Range<usize>> {
    if header.has_error() {
        return None;
    }
    let start = header.end_byte();
    let length = crate::macro_control_flow::replacement_end(&source[start..])?;
    Some(start..start + length)
}

pub(super) fn macro_replacement<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    source.get(macro_replacement_range(node, source)?)
}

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

pub(super) fn boolean_parameter_count(node: Node<'_>, source: &str) -> u64 {
    let Some(parameters) = parameters(node) else {
        return 0;
    };
    parameters
        .named_children(&mut parameters.walk())
        .filter(|child| {
            matches!(
                child.kind(),
                "parameter_declaration" | "optional_parameter_declaration"
            )
        })
        .filter(|child| {
            child
                .child_by_field_name("type")
                .is_some_and(|ty| &source[ty.byte_range()] == "bool")
                && direct_value_declarator(child.child_by_field_name("declarator"))
        })
        .count() as u64
}

// A parenthesized or attributed identifier still denotes a scalar value;
// pointers, references, arrays and function declarators do not.
fn direct_value_declarator(mut declarator: Option<Node<'_>>) -> bool {
    while let Some(node) = declarator {
        match node.kind() {
            "identifier" => return true,
            "parenthesized_declarator" | "attributed_declarator" => {
                declarator = inner_declarator(node);
            }
            _ => return false,
        }
    }
    true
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

pub(super) fn conditional_scope(node: Node<'_>, source: &str) -> Option<Scope> {
    if conditional_decision(node).is_some() || is_condition(node) {
        Some(scope("conditional-expression", &spelling(node, source)))
    } else {
        None
    }
}

fn is_condition(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        matches!(
            parent.kind(),
            "if_statement"
                | "while_statement"
                | "do_statement"
                | "for_statement"
                | "switch_statement"
        ) && parent.child_by_field_name("condition") == Some(node)
    })
}

pub(super) fn conditional_decision(node: Node<'_>) -> Option<Decision> {
    if node.kind() == "conditional_expression" {
        Some(Decision::Branch)
    } else {
        decision(node).filter(|decision| matches!(decision, Decision::ShortCircuit))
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
