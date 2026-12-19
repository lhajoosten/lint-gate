use crate::grammar::{Decision, Language, Scope};
use crate::model::{
    Callable, Diagnostic, EmptyHandler, ErrorKind, FinallyExit, Identity, MacroControlFlow, Rule,
};
use crate::{cognitive, duplication};
use std::collections::BTreeMap;
use tree_sitter::{Node, Parser};

#[derive(Default)]
pub struct Analysis {
    pub callables: Vec<Callable>,
    pub finally_exits: Vec<FinallyExit>,
    pub empty_handlers: Vec<EmptyHandler>,
    pub macro_control_flow: Vec<MacroControlFlow>,
    pub diagnostics: Vec<Diagnostic>,
    pub scope_counts: BTreeMap<Identity, usize>,
    pub duplication: Vec<duplication::Source>,
}

struct Frame {
    cyclomatic_index: Option<usize>,
    modified_index: Option<usize>,
    cognitive_index: Option<usize>,
    depth: u32,
}

pub struct AnalysisOptions {
    pub duplication_budget: Option<(usize, usize)>,
    pub cyclomatic_enabled: bool,
    pub modified_enabled: bool,
    pub conditional_enabled: bool,
    pub explain: bool,
    pub cognitive_enabled: bool,
    pub finally_enabled: bool,
    pub empty_handler_enabled: bool,
    pub macro_control_flow_enabled: bool,
    pub callable_lines_enabled: bool,
    pub nesting_enabled: bool,
    pub parameters_enabled: bool,
    pub boolean_parameters_enabled: bool,
}

pub fn analyze(
    path: &str,
    language: Language,
    source: &str,
    options: AnalysisOptions,
) -> Result<Analysis, Diagnostic> {
    let parser_error =
        |message: &str| Diagnostic::new(ErrorKind::ParseError, Some(path.to_owned()), message);
    let parsing = crate::timing::span("parsing");
    let mut parser = Parser::new();
    parser
        .set_language(&language.grammar())
        .map_err(|error| parser_error(&error.to_string()))?;
    let tree = language
        .parse(&mut parser, source)
        .ok_or_else(|| parser_error("Tree-sitter returned no syntax tree"))?;
    drop(parsing);
    let _analysis = crate::timing::span("scoring_and_token_collection");
    let mut state = WalkState::new(path, language, source, options);
    let mut cursor = tree.walk();
    loop {
        state.enter(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            state.exit(cursor.node());
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Ok(state.finish());
            }
        }
    }
}

struct ConditionFrame<'tree> {
    root: Node<'tree>,
    owner_depth: usize,
    index: usize,
}

struct WalkEntry {
    entered_scope: bool,
    is_callable: bool,
    nested: u32,
    suspended_callable: bool,
}

struct WalkState<'source, 'tree> {
    path: &'source str,
    language: Language,
    source: &'source str,
    options: AnalysisOptions,
    cognitive: bool,
    result: Analysis,
    duplicate_source: Option<duplication::Source>,
    scope: Vec<Scope>,
    active: Vec<Frame>,
    conditions: Vec<ConditionFrame<'tree>>,
    suspended_callables: Vec<(Frame, Scope)>,
    entries: Vec<WalkEntry>,
    ancestors: Vec<Node<'tree>>,
}

impl<'source, 'tree> WalkState<'source, 'tree> {
    fn new(
        path: &'source str,
        language: Language,
        source: &'source str,
        options: AnalysisOptions,
    ) -> Self {
        let duplicate_source = options
            .duplication_budget
            .map(|_| duplication::Source::new(path));
        let cognitive = options.cognitive_enabled && Rule::CognitiveComplexity.supports(language);
        Self {
            path,
            language,
            source,
            options,
            cognitive,
            duplicate_source,
            result: Analysis::default(),
            scope: Vec::new(),
            active: Vec::new(),
            conditions: Vec::new(),
            suspended_callables: Vec::new(),
            entries: Vec::new(),
            ancestors: Vec::new(),
        }
    }

    fn enter(&mut self, node: Node<'tree>) {
        self.collect_parse_error(node);
        // C++ init-captures are evaluated while constructing a lambda, in the
        // surrounding callable. Resume the lambda's scope after its captures.
        let suspended_callable = self.suspend_lambda_for_captures(node);
        let callable = self.language.callable(node, self.source);
        let is_callable = callable.is_some();
        let new_scope = callable.or_else(|| self.language.container(node, self.source));
        let entered_scope = new_scope.is_some();
        if let Some(new_scope) = new_scope {
            self.enter_scope(node, new_scope, is_callable);
        }
        self.collect_control_flow(node);
        if self.options.macro_control_flow_enabled {
            self.result
                .macro_control_flow
                .extend(crate::macro_control_flow::detect(
                    self.path,
                    node,
                    self.source,
                    &mut self.result.scope_counts,
                ));
        }
        self.collect_condition(node);
        let nested = self.score_node(node, is_callable);
        self.collect_duplication(node);
        self.entries.push(WalkEntry {
            entered_scope,
            is_callable,
            nested,
            suspended_callable,
        });
        self.ancestors.push(node);
    }

    fn suspend_lambda_for_captures(&mut self, node: Node<'tree>) -> bool {
        if self.language != Language::Cpp
            || node.kind() != "lambda_capture_specifier"
            || node
                .parent()
                .and_then(|parent| self.language.lambda_captures(parent))
                != Some(node)
        {
            return false;
        }
        let frame = self.active.pop().expect("capture has a lambda frame");
        let scope = self.scope.pop().expect("capture has a lambda scope");
        self.suspended_callables.push((frame, scope));
        true
    }

    fn collect_parse_error(&mut self, node: Node<'tree>) {
        if node.is_error() || node.is_missing() {
            let mut message = if node.is_missing() {
                format!("Tree-sitter expected {}", node.kind())
            } else {
                "Tree-sitter could not parse this syntax".to_owned()
            };
            if self.language == Language::Cpp {
                message.push_str("; C++ is parsed without macro expansion or build configuration. Check this syntax or exclude the unsupported source from the policy.");
            }
            let mut diagnostic =
                Diagnostic::new(ErrorKind::ParseError, Some(self.path.to_owned()), &message);
            diagnostic.range = Some(node.range().into());
            self.result.diagnostics.push(diagnostic);
        }
    }

    fn enter_scope(&mut self, node: Node<'tree>, new_scope: Scope, is_callable: bool) {
        self.scope.push(new_scope);
        let identity = Identity {
            path: self.path.to_owned(),
            language: self.language,
            scope: self.scope.clone(),
        };
        let count = self
            .result
            .scope_counts
            .entry(identity.clone())
            .or_default();
        // C++ namespaces can be reopened in one file and still name one scope.
        if self.language == Language::Cpp && node.kind() == "namespace_definition" {
            *count = 1;
        } else {
            *count += 1;
        }
        if is_callable {
            self.active.push(register_callable(
                &mut self.result.callables,
                &identity,
                node,
                &self.options,
                self.cognitive,
                self.source,
            ));
        }
    }

    fn collect_control_flow(&mut self, node: Node<'tree>) {
        if self.options.finally_enabled {
            collect_finally(
                &mut self.result.finally_exits,
                self.path,
                self.language,
                node,
                self.source,
                &self.scope,
                &self.ancestors,
            );
        }
        collect_empty_handler(
            &mut self.result.empty_handlers,
            self.path,
            self.language,
            node,
            self.source,
            &self.scope,
            self.options.empty_handler_enabled,
        );
    }

    fn collect_condition(&mut self, node: Node<'tree>) {
        if !self.options.conditional_enabled {
            return;
        }
        let owner_depth = self.active.len();
        if self
            .conditions
            .last()
            .is_none_or(|frame| frame.owner_depth != owner_depth)
        {
            if let Some(condition) = self.language.conditional_scope(node, self.source) {
                self.start_condition(node, condition, owner_depth);
            }
        }
        if let Some(frame) = self
            .conditions
            .last()
            .filter(|frame| frame.owner_depth == owner_depth)
        {
            score_decision(
                &mut self.result.callables[frame.index],
                self.language.conditional_decision(node),
                node,
                self.options.explain,
            );
        }
    }

    fn start_condition(&mut self, node: Node<'tree>, condition: Scope, owner_depth: usize) {
        let name = condition.name.clone();
        let mut scope = self.scope.clone();
        scope.push(condition);
        let identity = Identity {
            path: self.path.to_owned(),
            language: self.language,
            scope,
        };
        *self
            .result
            .scope_counts
            .entry(identity.clone())
            .or_default() += 1;
        self.conditions.push(ConditionFrame {
            root: node,
            owner_depth,
            index: self.result.callables.len(),
        });
        self.result.callables.push(Callable {
            rule: Rule::ConditionalExpressionComplexity,
            identity,
            name,
            range: node.range().into(),
            score: 1,
            contributions: Vec::new(),
        });
    }

    fn score_node(&mut self, node: Node<'tree>, is_callable: bool) -> u32 {
        let Some(frame) = self.active.last_mut() else {
            return 0;
        };
        if let Some(index) = frame.cyclomatic_index {
            score_decision(
                &mut self.result.callables[index],
                self.language.decision(node),
                node,
                self.options.explain,
            );
        }
        if let Some(index) = frame.modified_index {
            score_decision(
                &mut self.result.callables[index],
                self.language.modified_decision(node),
                node,
                self.options.explain,
            );
        }
        let Some(index) = frame.cognitive_index else {
            return 0;
        };
        let nested = if is_callable {
            0
        } else {
            cognitive::nesting(self.language, node, &self.ancestors)
        };
        frame.depth += nested;
        let metric = &mut self.result.callables[index];
        metric.score += u64::from(cognitive::score_for_language(
            self.language,
            node,
            &self.ancestors,
            frame.depth,
            &mut metric.contributions,
        ));
        nested
    }

    fn collect_duplication(&mut self, node: Node<'tree>) {
        if let Some(collector) = self.duplicate_source.as_mut() {
            collector.enter(node, self.source, self.language, &self.scope);
            let (tokens, bytes) = self
                .options
                .duplication_budget
                .expect("collector has a budget");
            if collector.tokens > tokens || collector.bytes > bytes {
                self.result.diagnostics.push(duplication::resource_limit());
                self.duplicate_source = None;
            }
        }
    }

    fn exit(&mut self, node: Node<'tree>) {
        if self
            .conditions
            .last()
            .is_some_and(|frame| frame.root == node)
        {
            self.conditions.pop();
        }
        if let Some(collector) = self.duplicate_source.as_mut() {
            collector.exit(node);
        }
        let WalkEntry {
            entered_scope,
            is_callable,
            nested,
            suspended_callable,
        } = self.entries.pop().expect("cursor has an entry");
        self.ancestors.pop();
        if entered_scope {
            self.scope.pop();
        }
        if is_callable {
            self.active.pop();
        }
        if nested > 0 {
            self.active
                .last_mut()
                .expect("nesting is inside a callable")
                .depth -= nested;
        }
        if suspended_callable {
            let (frame, scope) = self
                .suspended_callables
                .pop()
                .expect("capture suspended a lambda");
            self.active.push(frame);
            self.scope.push(scope);
        }
    }

    fn finish(mut self) -> Analysis {
        if self
            .result
            .diagnostics
            .iter()
            .any(|error| error.kind == ErrorKind::ParseError)
        {
            self.result.callables.clear();
            self.result.finally_exits.clear();
            self.result.empty_handlers.clear();
            self.result.macro_control_flow.clear();
            self.result.scope_counts.clear();
        } else {
            self.result.duplication.extend(self.duplicate_source);
        }
        self.result
    }
}

fn score_decision(
    metric: &mut Callable,
    decision: Option<Decision>,
    node: Node<'_>,
    explain: bool,
) {
    if let Some(decision) = decision {
        metric.score += 1;
        if explain {
            record_decision(metric, decision, node);
        }
    }
}

fn record_decision(metric: &mut Callable, decision: Decision, node: Node<'_>) {
    let construct = match decision {
        Decision::Branch => "branch",
        Decision::Loop => "loop",
        Decision::ShortCircuit => "short circuit",
        Decision::Guard => "guard",
        Decision::ConditionalExit => "conditional exit",
        Decision::OptionalAccess => "optional access",
        Decision::DefaultValue => "default value",
    };
    if let Some(group) = metric
        .contributions
        .iter_mut()
        .find(|item| item.construct == construct)
    {
        group.points += 1;
    } else {
        metric.contributions.push(crate::model::Contribution {
            construct,
            points: 1,
            nesting: 0,
            range: node.range().into(),
        });
    }
}

fn register_callable(
    callables: &mut Vec<Callable>,
    identity: &Identity,
    node: Node<'_>,
    options: &AnalysisOptions,
    cognitive: bool,
    source: &str,
) -> Frame {
    let base = callables.len();
    for rule in [
        Rule::CyclomaticComplexity,
        Rule::ModifiedCyclomaticComplexity,
        Rule::CognitiveComplexity,
        Rule::CallableLines,
        Rule::NestingDepth,
        Rule::ParameterCount,
        Rule::BooleanParameterCount,
    ]
    .into_iter()
    .filter(|rule| match rule {
        Rule::CyclomaticComplexity => options.cyclomatic_enabled,
        Rule::ModifiedCyclomaticComplexity => options.modified_enabled,
        Rule::CognitiveComplexity => cognitive,
        Rule::CallableLines => options.callable_lines_enabled,
        Rule::NestingDepth => options.nesting_enabled,
        Rule::ParameterCount => options.parameters_enabled,
        Rule::BooleanParameterCount => options.boolean_parameters_enabled,
        Rule::SourceDuplication
        | Rule::FinallyExit
        | Rule::EmptyHandler
        | Rule::ConditionalExpressionComplexity
        | Rule::MacroControlFlow => false,
    }) {
        callables.push(Callable {
            rule,
            identity: identity.clone(),
            name: identity.scope.last().expect("callable scope").name.clone(),
            range: callable_range(node, identity.language),
            score: match rule {
                Rule::CallableLines => callable_lines(node, identity.language, source),
                Rule::NestingDepth => nesting_depth(node, identity.language, source),
                Rule::ParameterCount => identity.language.parameter_count(node, source),
                Rule::BooleanParameterCount => {
                    identity.language.boolean_parameter_count(node, source)
                }
                _ => u64::from(matches!(
                    rule,
                    Rule::CyclomaticComplexity | Rule::ModifiedCyclomaticComplexity
                )),
            },
            contributions: Vec::new(),
        });
    }
    Frame {
        cyclomatic_index: options.cyclomatic_enabled.then_some(base),
        modified_index: options
            .modified_enabled
            .then_some(base + usize::from(options.cyclomatic_enabled)),
        cognitive_index: cognitive.then_some(
            base + usize::from(options.cyclomatic_enabled) + usize::from(options.modified_enabled),
        ),
        depth: 0,
    }
}

fn collect_finally(
    exits: &mut Vec<FinallyExit>,
    path: &str,
    language: Language,
    node: Node<'_>,
    source: &str,
    scope: &[Scope],
    ancestors: &[Node<'_>],
) {
    if crate::finally::leaves_finally(language, node, source, ancestors) {
        exits.push(FinallyExit {
            rule: Rule::FinallyExit,
            identity: Identity { path: path.to_owned(), language, scope: scope.to_vec() },
            name: scope.last().map_or_else(|| "<module>".to_owned(), |part| part.name.clone()),
            range: crate::finally::transfer_range(language, node, source),
            transfer: node.kind().trim_end_matches("_statement").to_owned(),
            message: "Control flow leaving finally can suppress an exception or override an earlier return.",
        });
    }
}

// Orchard attaches Rust attributes to function nodes; preserve the previous
// report range, which started at the declaration following those attributes.
fn callable_range(node: Node<'_>, language: Language) -> crate::model::Range {
    let mut range = node.range();
    if language == Language::Rust && node.kind() == "function_item" {
        let mut cursor = node.walk();
        if let Some(start) = node
            .children(&mut cursor)
            .find(|child| child.kind() != "attributes" && !child.is_extra())
        {
            range.start_byte = start.start_byte();
            range.start_point = start.start_position();
        }
    }
    range.into()
}

fn nesting_depth(node: Node<'_>, language: Language, source: &str) -> u64 {
    let Some(body) = language.body(node) else {
        return 0;
    };
    let mut stack = vec![(body, 0)];
    let mut maximum = 0;
    while let Some((current, depth)) = stack.pop() {
        if starts_nested_callable(current, language, source) {
            stack.extend(
                language
                    .lambda_captures(current)
                    .map(|captures| (captures, depth)),
            );
            continue;
        }
        let depth = depth + flow_levels(current);
        maximum = maximum.max(depth);
        stack.extend(
            current
                .named_children(&mut current.walk())
                .map(|child| (child, depth)),
        );
    }
    maximum
}

fn flow_levels(node: Node<'_>) -> u64 {
    match node.kind() {
        "if_statement" | "if_expression" => u64::from(
            node.parent()
                .is_none_or(|parent| parent.kind() != "else_clause"),
        ),
        "match_expression"
        | "while_expression"
        | "for_expression"
        | "loop_expression"
        | "for_statement"
        | "for_in_statement"
        | "for_range_loop"
        | "while_statement"
        | "do_statement"
        | "switch_statement"
        | "try_statement"
        | "seh_try_statement"
        | "ternary_expression"
        | "conditional_expression"
        | "match_statement" => 1,
        "list_comprehension"
        | "set_comprehension"
        | "dictionary_comprehension"
        | "generator_expression" => node
            .named_children(&mut node.walk())
            .filter(|child| child.kind() == "for_in_clause")
            .count() as u64,
        _ => 0,
    }
}

// Only tokens in the body belong to this callable; nested callables own their bodies.
fn callable_lines(node: Node<'_>, language: Language, source: &str) -> u64 {
    let Some(body) = language.body(node) else {
        return 0;
    };
    let mut rows = std::collections::BTreeSet::new();
    let mut stack = vec![body];
    while let Some(current) = stack.pop() {
        if starts_nested_callable(current, language, source) {
            skip_callable_attributes(&mut stack, current, language);
            stack.extend(language.lambda_captures(current));
            continue;
        }
        if matches!(current.kind(), "comment" | "line_comment" | "block_comment") {
            continue;
        }
        if current.child_count() == 0 {
            if matches!(current.kind(), "{" | "}") {
                continue;
            }
            let text = &source[current.byte_range()];
            for (offset, line) in text.split('\n').enumerate() {
                if !line.trim().is_empty() {
                    rows.insert(current.start_position().row + offset);
                }
            }
        } else {
            let mut cursor = current.walk();
            stack.extend(current.children(&mut cursor));
        }
    }
    rows.len() as u64
}

fn starts_nested_callable(node: Node<'_>, language: Language, source: &str) -> bool {
    let declaration = if language == Language::Python && node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    };
    language.callable(declaration, source).is_some()
}

fn collect_empty_handler(
    handlers: &mut Vec<EmptyHandler>,
    path: &str,
    language: Language,
    node: Node<'_>,
    source: &str,
    scope: &[Scope],
    enabled: bool,
) {
    if let Some((cause, body_shape)) = enabled
        .then(|| crate::empty_handler::detect(language, node, source))
        .flatten()
    {
        handlers.push(EmptyHandler {
            rule: Rule::EmptyHandler,
            identity: Identity {
                path: path.to_owned(),
                language,
                scope: scope.to_vec(),
            },
            name: scope
                .last()
                .map_or_else(|| "<module>".to_owned(), |part| part.name.clone()),
            range: node.range().into(),
            cause,
            body_shape,
            message: "This handler silently discards an exception.",
        });
    }
}

// Detached attributes precede the callable as siblings, visited in reverse order.
fn skip_callable_attributes<'tree>(
    pending: &mut Vec<Node<'tree>>,
    node: Node<'tree>,
    language: Language,
) {
    let attribute = match (language, node.kind()) {
        (Language::Rust, "function_item") => "attribute_item",
        (Language::Typescript | Language::Tsx, "method_definition") => "decorator",
        _ => return,
    };
    let mut previous = node.prev_sibling();
    while let Some(sibling) = previous {
        if pending.last() != Some(&sibling) || !(sibling.is_extra() || sibling.kind() == attribute)
        {
            break;
        }
        pending.pop();
        previous = sibling.prev_sibling();
    }
}

#[cfg(test)]
mod python_cognitive_tests {
    use super::*;

    fn score(source: &str) -> (u64, Vec<(&'static str, u32)>) {
        let analysis = analyze(
            "test.py",
            Language::Python,
            source,
            AnalysisOptions {
                duplication_budget: None,
                cyclomatic_enabled: false,
                modified_enabled: false,
                conditional_enabled: false,
                explain: false,
                cognitive_enabled: true,
                finally_enabled: false,
                empty_handler_enabled: false,
                macro_control_flow_enabled: false,
                callable_lines_enabled: false,
                nesting_enabled: false,
                parameters_enabled: false,
                boolean_parameters_enabled: false,
            },
        )
        .unwrap();
        assert!(analysis.diagnostics.is_empty());
        let metric = &analysis.callables[0];
        (
            metric.score,
            metric
                .contributions
                .iter()
                .map(|c| (c.construct, c.points))
                .collect(),
        )
    }

    #[test]
    fn branches_headers_and_unscored_blocks() {
        let source = "def f(x):\n    if (1 if x else 2):\n        while x:\n            pass\n    elif x:\n        if x: pass\n    else:\n        for x in y:\n            pass\n    try:\n        with x:\n            pass\n    except* ValueError:\n        if x: pass\n    else:\n        pass\n    finally:\n        pass\n";
        assert_eq!(
            score(source),
            (
                14,
                vec![
                    ("if", 1),
                    ("conditional expression", 1),
                    ("while", 2),
                    ("elif", 1),
                    ("if", 2),
                    ("else", 1),
                    ("for", 2),
                    ("except", 1),
                    ("if", 2),
                    ("else", 1)
                ]
            )
        );
    }

    #[test]
    fn comprehensions_follow_evaluation_depth() {
        let source = "def f(xs):\n    return [[z for z in x] for x in [y for y in xs] if x for q in [a for a in x] if q]\n";
        assert_eq!(
            score(source),
            (
                14,
                vec![
                    ("comprehension for", 3),
                    ("comprehension for", 1),
                    ("comprehension for", 1),
                    ("comprehension if", 2),
                    ("comprehension for", 2),
                    ("comprehension for", 2),
                    ("comprehension if", 3)
                ]
            )
        );
    }

    #[test]
    fn conditional_comments_do_not_change_branch_depth() {
        let source = "def f(a,b,c):\n    return ((1 if a else 2)  # first branch\n            if b else (3 if c else 4)  # second branch\n           )\n";
        assert_eq!(
            score(source),
            (
                5,
                vec![
                    ("conditional expression", 1),
                    ("conditional expression", 2),
                    ("conditional expression", 2)
                ]
            )
        );
    }

    #[test]
    fn logical_runs_break_at_not_and_calls() {
        assert_eq!(
            score(
                "def f(a,b,c,d):\n    return a and (b and c) or not (a or b) and call(c and d)\n"
            ),
            (
                5,
                vec![("and", 1), ("or", 1), ("and", 1), ("or", 1), ("and", 1)]
            )
        );
    }
}
