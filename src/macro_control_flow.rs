//! Detect explicit control flow in the unexpanded replacement list of a C++ macro.
use crate::grammar::{Language, Scope};
use crate::model::{Identity, MacroControlFlow, Rule};
use tree_sitter::Node;

pub fn detect(path: &str, node: Node<'_>, source: &str) -> Option<MacroControlFlow> {
    if !matches!(node.kind(), "preproc_def" | "preproc_function_def") {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    let replacement = Language::Cpp.macro_replacement(node, source)?;
    let construct = hidden_construct(replacement)?;
    let text = source.get(name.byte_range())?.to_owned();
    Some(MacroControlFlow {
        rule: Rule::MacroControlFlow,
        identity: Identity {
            path: path.to_owned(),
            language: Language::Cpp,
            scope: vec![Scope {
                kind: "macro".into(),
                name: text.clone(),
            }],
        },
        name: text,
        range: name.range().into(),
        construct,
        message: "Macro replacement hides control flow from source-level callable analysis.",
    })
}

fn hidden_construct(replacement: &str) -> Option<&'static str> {
    // C++ removes escaped newlines before recognizing preprocessing tokens.
    let spliced = replacement.replace("\\\r\n", "").replace("\\\n", "");
    let mut remaining = spliced.as_str();
    loop {
        remaining = remaining.trim_start();
        if remaining.is_empty() {
            return None;
        }
        if let Some(after) = skip_non_code(remaining) {
            remaining = after;
            continue;
        }
        let (token, after) = next_token(remaining);
        if let Some(construct) = control_token(token) {
            return Some(construct);
        }
        remaining = after;
    }
}

fn control_token(token: &str) -> Option<&'static str> {
    [
        "if",
        "else",
        "for",
        "while",
        "do",
        "switch",
        "case",
        "default",
        "catch",
        "__try",
        "__except",
        "return",
        "co_return",
        "break",
        "continue",
        "goto",
        "throw",
        "?",
    ]
    .into_iter()
    .find(|construct| *construct == token)
}

fn skip_non_code(text: &str) -> Option<&str> {
    if let Some(comment) = text.strip_prefix("//") {
        return Some(comment.split_once('\n').map_or("", |(_, tail)| tail));
    }
    if let Some(comment) = text.strip_prefix("/*") {
        return Some(comment.split_once("*/").map_or("", |(_, tail)| tail));
    }
    if let Some(tail) = raw_literal(text) {
        return Some(tail);
    }
    let quote = text.chars().next()?;
    matches!(quote, '\'' | '"').then(|| quoted_literal(text, quote))
}

fn raw_literal(text: &str) -> Option<&str> {
    let rest = ["R\"", "u8R\"", "uR\"", "UR\"", "LR\""]
        .into_iter()
        .find_map(|prefix| text.strip_prefix(prefix))?;
    let (delimiter, content) = rest.split_once('(')?;
    if delimiter.len() > 16
        || delimiter
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ')' | '\\'))
    {
        return None;
    }
    let terminator = format!("){delimiter}\"");
    Some(content.split_once(&terminator).map_or("", |(_, tail)| tail))
}

fn quoted_literal(text: &str, quote: char) -> &str {
    let mut escaped = false;
    for (offset, character) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == quote {
            return &text[offset + character.len_utf8()..];
        }
    }
    ""
}

fn next_token(text: &str) -> (&str, &str) {
    let first = text.chars().next().expect("nonempty replacement");
    let numeric = first.is_ascii_digit();
    let end = if identifier_char(first) {
        text.find(|c| !(identifier_char(c) || numeric && matches!(c, '\'' | '.')))
            .unwrap_or(text.len())
    } else {
        first.len_utf8()
    };
    text.split_at(end)
}

fn identifier_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || !c.is_ascii()
}
