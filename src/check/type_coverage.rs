//! Evidence for a selected input is insufficient when the type engine silently
//! skipped it or an inline instruction can hide the required import resolution.
//! This does not interpret imports, run another type checker or alter source.
use super::{Engine, Result, native, plan::Job, report::Position};
use crate::grammar::Language;
use regex::Regex;
use serde::Serialize;
use std::path::Path;
use std::sync::LazyLock;
use tree_sitter::Parser;

pub const CONTRACT: &str = "required@1";

#[derive(Serialize)]
pub struct Gap {
    rule: &'static str,
    path: String,
    start: Position,
    directive: &'static str,
}

impl Gap {
    pub fn describe(&self) -> String {
        format!(
            "{}:{}:{}: {} prevents verification of required type coverage ({})",
            self.path, self.start.line, self.start.column, self.directive, self.rule
        )
    }
}

/// The first gap in lexical file order invalidates the job. Continue reporting
/// independent native findings, including defects in that same file.
pub fn first(job: &Job, tree: &Path) -> Result<Option<Gap>> {
    if job.type_coverage.is_none() {
        return Ok(None);
    }
    for file in &job.files {
        let path = job.relative(file);
        let source = native::source(tree, &path)?;
        if let Some((offset, directive)) = directive(job.engine, file, &source)? {
            return Ok(Some(Gap {
                rule: "lint-gate/unverified-type-coverage",
                path,
                start: native::byte_position(&source, offset)?,
                directive,
            }));
        }
    }
    Ok(None)
}

type Marker = (usize, &'static str);

fn grammar(engine: Engine, file: &str, text: &str) -> Option<Language> {
    static TS: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)@ts-").unwrap());
    if engine == Engine::Ty {
        text.contains("ignore").then_some(Language::Python)
    } else {
        TS.is_match(text).then_some(if file.ends_with('x') {
            Language::Tsx
        } else {
            Language::Typescript
        })
    }
}

fn directive(engine: Engine, file: &str, text: &str) -> Result<Option<Marker>> {
    let Some(language) = grammar(engine, file, text) else {
        return Ok(None);
    };
    let mut parser = Parser::new();
    parser
        .set_language(&language.grammar())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(text, None)
        .filter(|tree| !tree.root_node().has_error())
        .ok_or_else(|| format!("cannot verify type coverage in {file:?}"))?;
    let mut cursor = tree.walk();
    let mut prologue = true;
    let mut disabled = None;
    loop {
        let node = cursor.node();
        if cursor.goto_first_child() {
            continue;
        }
        if node.kind() == "comment" {
            let comment = &text[node.byte_range()];
            let found = if engine == Engine::Ty {
                python(comment)
            } else {
                typescript(comment, node.start_byte(), prologue, &mut disabled)
            };
            if let Some((offset, name)) = found {
                return Ok(Some((node.start_byte() + offset, name)));
            }
        } else if node.kind() != "hash_bang_line" {
            prologue = false;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(disabled);
            }
        }
    }
}

fn python(comment: &str) -> Option<Marker> {
    static IGNORE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"#\s*ty\s*:\s*ignore\b(?:\s*\[([^\]]*)\])?").unwrap());
    IGNORE.captures_iter(comment).find_map(|cap| {
        let hides_imports = cap.get(1).is_none_or(|codes| {
            codes
                .as_str()
                .split(',')
                .map(str::trim)
                .any(|rule| matches!(rule, "import-not-found" | "unresolved-import"))
        });
        hides_imports.then(|| (cap.get(0).unwrap().start(), "ty: ignore"))
    })
}

fn typescript(
    comment: &str,
    offset: usize,
    prologue: bool,
    disabled: &mut Option<Marker>,
) -> Option<Marker> {
    // The pinned TS backend tokenizes file pragmas as ASCII letters and
    // hyphens. A trailing colon, underscore or digit terminates the name.
    // Line suppressions accept longer slash runs and match by prefix.
    static FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^///?(?i-u:\s*(@ts-(no)?check))(?:[^a-zA-Z-]|$)").unwrap());
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?-u)^\s*(?://+|/\*+|\*+)?\s*(@ts-(ignore|expect-error))").unwrap()
    });
    // The last leading check/nocheck pragma wins. These directives only
    // apply in single-line comments, before the first statement.
    if prologue && let Some(cap) = FILE.captures(comment) {
        *disabled = cap
            .get(2)
            .map(|_| (offset + cap.get(1).unwrap().start(), "@ts-nocheck"));
    }
    let tail = comment.rsplit('\n').next()?;
    let cap = LINE.captures(tail)?;
    let start = comment.len() - tail.len() + cap.get(1)?.start();
    let name = if &cap[2] == "ignore" {
        "@ts-ignore"
    } else {
        "@ts-expect-error"
    };
    Some((start, name))
}

// A baseline can be changed independently of the trusted policy. Ty merges
// exemption arrays, and per-file overrides take precedence over --error.
pub fn ty_config(settings: &toml::Table) -> Result<()> {
    if settings.contains_key("baseline") || exempt(settings) {
        return Err("required ty coverage cannot rely on a baseline or exempt imports".into());
    }
    if let Some(overrides) = settings.get("overrides").and_then(toml::Value::as_array) {
        for entry in overrides {
            let entry = entry.as_table().ok_or("invalid ty override")?;
            if exempt(entry) || overrides_resolution(entry) {
                return Err("ty override can suppress required import resolution".into());
            }
        }
    }
    Ok(())
}

fn exempt(settings: &toml::Table) -> bool {
    let Some(analysis) = settings.get("analysis") else {
        return false;
    };
    ["allowed-unresolved-imports", "replace-imports-with-any"]
        .iter()
        .any(|key| {
            analysis
                .get(*key)
                .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
        })
}

fn overrides_resolution(settings: &toml::Table) -> bool {
    let respect = settings
        .get("analysis")
        .and_then(|v| v.get("respect-type-ignore-comments"));
    if respect.is_some_and(|v| v.as_bool() != Some(false)) {
        return true;
    }
    let Some(rules) = settings.get("rules") else {
        return false;
    };
    ["all", "import-not-found", "unresolved-import"]
        .iter()
        .any(|key| {
            rules
                .get(*key)
                .is_some_and(|level| level.as_str() != Some("error"))
        })
}
