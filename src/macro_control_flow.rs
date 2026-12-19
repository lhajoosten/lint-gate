//! Detect explicit control flow in the unexpanded replacement list of a C++ macro.
use crate::grammar::{Language, Scope};
use crate::model::{Identity, MacroControlFlow, Rule};
use std::collections::BTreeMap;
use tree_sitter::Node;

pub fn detect(
    path: &str,
    node: Node<'_>,
    source: &str,
    scope_counts: &mut BTreeMap<Identity, usize>,
) -> Option<MacroControlFlow> {
    if !matches!(node.kind(), "preproc_def" | "preproc_function_def") {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    let text = source.get(name.byte_range())?.to_owned();
    let identity = Identity {
        path: path.to_owned(),
        language: Language::Cpp,
        scope: vec![Scope {
            kind: "macro".into(),
            name: text.clone(),
        }],
    };
    *scope_counts.entry(identity.clone()).or_default() += 1;
    let replacement = Language::Cpp.macro_replacement(node, source)?;
    let construct = scan_replacement(replacement)?.construct?;
    Some(MacroControlFlow {
        rule: Rule::MacroControlFlow,
        identity,
        name: text,
        range: name.range().into(),
        construct,
        message: "Macro replacement hides control flow from source-level callable analysis.",
    })
}

struct Replacement {
    end: usize,
    construct: Option<&'static str>,
}

pub(crate) fn replacement_end(source: &str) -> Option<usize> {
    Some(scan_replacement(source)?.end)
}

// Track physical offsets while reading logical preprocessing characters. Only
// a newline outside a comment or literal ends the directive.
fn scan_replacement(source: &str) -> Option<Replacement> {
    let mut cursor = Cursor { remaining: source };
    let mut construct = None;
    loop {
        cursor.skip_splices();
        match cursor.peek() {
            None | Some('\n') => break,
            Some(character) if character.is_whitespace() => {
                cursor.next();
            }
            Some(_) => {
                if !skip_non_code(&mut cursor)? {
                    let token = cursor.token();
                    construct = construct.or_else(|| control_token(&token));
                }
            }
        }
    }
    Some(Replacement {
        end: source.len() - cursor.remaining.len(),
        construct,
    })
}

#[derive(Clone, Copy)]
struct Cursor<'a> {
    remaining: &'a str,
}

impl Cursor<'_> {
    fn skip_splices(&mut self) {
        while let Some(tail) = self
            .remaining
            .strip_prefix("\\\r\n")
            .or_else(|| self.remaining.strip_prefix("\\\n"))
        {
            self.remaining = tail;
        }
    }

    fn next(&mut self) -> Option<char> {
        self.skip_splices();
        let character = self.remaining.chars().next()?;
        self.remaining = &self.remaining[character.len_utf8()..];
        Some(character)
    }

    fn peek(self) -> Option<char> {
        let mut cursor = self;
        cursor.next()
    }

    fn eat(&mut self, token: &str) -> bool {
        let mut cursor = *self;
        if token
            .chars()
            .all(|character| cursor.next() == Some(character))
        {
            *self = cursor;
            true
        } else {
            false
        }
    }

    fn token(&mut self) -> String {
        let first = self.next().expect("nonempty replacement");
        let mut token = String::from(first);
        if identifier_char(first) {
            let numeric = first.is_ascii_digit();
            while let Some(character) = self
                .peek()
                .filter(|c| identifier_char(*c) || numeric && matches!(c, '\'' | '.'))
            {
                token.push(character);
                self.next();
            }
        }
        token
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

// None means a recognized token was not terminated, so parser recovery must
// not mask the incomplete definition.
fn skip_non_code(cursor: &mut Cursor<'_>) -> Option<bool> {
    if cursor.eat("//") {
        while cursor.peek().is_some_and(|c| c != '\n') {
            cursor.next();
        }
        return Some(true);
    }
    if cursor.eat("/*") {
        while !cursor.eat("*/") {
            cursor.next()?;
        }
        return Some(true);
    }
    if raw_literal(cursor)? {
        return Some(true);
    }
    let quote = cursor.peek()?;
    if matches!(quote, '\'' | '"') {
        quoted_literal(cursor, quote)?;
        return Some(true);
    }
    Some(false)
}

fn raw_literal(cursor: &mut Cursor<'_>) -> Option<bool> {
    if !["R\"", "u8R\"", "uR\"", "UR\"", "LR\""]
        .into_iter()
        .any(|prefix| cursor.eat(prefix))
    {
        return Some(false);
    }
    // Phase-two newline splicing is reverted inside raw string literals.
    let (delimiter, content) = cursor.remaining.split_once('(')?;
    if delimiter.len() > 16
        || delimiter
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ')' | '\\'))
    {
        return None;
    }
    let terminator = format!("){delimiter}\"");
    cursor.remaining = content.split_once(&terminator)?.1;
    Some(true)
}

fn quoted_literal(cursor: &mut Cursor<'_>, quote: char) -> Option<()> {
    cursor.next();
    loop {
        match cursor.next()? {
            character if character == quote => return Some(()),
            '\\' => {
                cursor.next()?;
            }
            '\n' => return None,
            _ => {}
        }
    }
}

fn identifier_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || !c.is_ascii()
}
