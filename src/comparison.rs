use crate::duplication::{Match, Occurrence, Pair};
use crate::model::{
    Callable, Diagnostic, EmptyHandler, FinallyExit, Identity, MacroControlFlow, Range, Rule,
};
use crate::policy::{BaselineScores, Policy, Severity};
use crate::{
    ScoredTree, Status, complexity_status, duplication_status, finally_exit_status, unique,
    unscored_status,
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Comparison {
    format_version: u32,
    pub(crate) status: &'static str,
    pub(crate) base_revision: Option<String>,
    pub(crate) candidate_revision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<&'static str>,
    pub base_diagnostics: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unchanged: Option<usize>,
    pub(crate) changes: Vec<Change>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) architecture: Option<crate::architecture::Delta>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) baseline_advice: Option<BaselineAdvice>,
}

#[derive(Default, Serialize, serde::Deserialize)]
pub(crate) struct BaselineAdvice {
    pub remove: usize,
    pub lower: usize,
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Category {
    New,
    Worsened,
    Improved,
    Fixed,
    Removed,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MatchStatus {
    Matched,
    Unmatched,
    Ambiguous,
}

#[derive(Serialize)]
pub(crate) struct Change {
    pub(crate) category: Category,
    pub(crate) match_status: MatchStatus,
    pub(crate) rule: Rule,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) limit: Option<u32>,
    pub(crate) previous: Option<Observation>,
    pub(crate) current: Option<Observation>,
}

#[derive(Serialize)]
pub(crate) struct Observation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) score: Option<u64>,
    pub(crate) status: Option<Status>,
    #[serde(flatten)]
    pub(crate) location: Location,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum Location {
    Callable {
        #[serde(flatten)]
        identity: Identity,
        name: String,
        range: Range,
    },
    FinallyExit {
        #[serde(flatten)]
        identity: Identity,
        name: String,
        range: Range,
        transfer: String,
        message: String,
    },
    EmptyHandler {
        #[serde(flatten)]
        identity: Identity,
        name: String,
        range: Range,
        cause: String,
        body_shape: String,
        message: String,
    },
    MacroControlFlow {
        #[serde(flatten)]
        identity: Identity,
        name: String,
        range: Range,
        construct: String,
        message: String,
    },
    Duplication {
        occurrences: [Occurrence; 2],
    },
}

impl Observation {
    fn position(&self) -> (&str, usize, usize) {
        let (path, range) = match &self.location {
            Location::Callable {
                identity, range, ..
            }
            | Location::EmptyHandler {
                identity, range, ..
            }
            | Location::FinallyExit {
                identity, range, ..
            }
            | Location::MacroControlFlow {
                identity, range, ..
            } => (&identity.path, range),
            Location::Duplication { occurrences } => (&occurrences[0].path, &occurrences[0].range),
        };
        (path, range.start.line, range.start.column)
    }
}

impl Change {
    fn order(&self) -> (Category, bool, (&str, usize, usize), Rule) {
        let occurrence = self.current.as_ref().or(self.previous.as_ref()).unwrap();
        (
            self.category,
            matches!(self.match_status, MatchStatus::Ambiguous),
            occurrence.position(),
            self.rule,
        )
    }
}

impl Comparison {
    pub fn new(base_revision: Option<String>, candidate_revision: Option<String>) -> Self {
        Self {
            format_version: 1,
            status: "unavailable",
            base_revision,
            candidate_revision,
            reason: None,
            base_diagnostics: Vec::new(),
            unchanged: None,
            changes: Vec::new(),
            architecture: None,
            baseline_advice: None,
        }
    }

    pub(crate) fn set_architecture(&mut self, delta: crate::architecture::Delta) {
        self.format_version = 3;
        self.architecture = Some(delta);
    }

    pub fn suggest_reductions(&mut self, report: &crate::Report) {
        if self.status != "complete"
            || report.mode != Some(crate::Mode::Baseline)
            || report.status() != 0
        {
            return;
        }
        let mut advice = BaselineAdvice::default();
        for change in &self.changes {
            if !matches!(change.match_status, MatchStatus::Matched)
                || change.previous.as_ref().and_then(|item| item.status) != Some(Status::Baselined)
            {
                continue;
            }
            match change.category {
                Category::Improved => advice.lower += 1,
                Category::Fixed => advice.remove += 1,
                _ => {}
            }
        }
        if advice.lower + advice.remove > 0 {
            self.baseline_advice = Some(advice);
        }
    }

    pub fn set_policy(&mut self, policy: &Policy) {
        if policy.finally_exit || policy.empty_handler || policy.macro_control_flow {
            self.format_version = 2;
        }
    }

    pub fn unavailable(&mut self, reason: &'static str) {
        self.reason = Some(reason);
    }

    pub fn compare(
        &mut self,
        base: &ScoredTree<'_>,
        candidate: &ScoredTree<'_>,
        policy: &Policy,
        baseline: &BaselineScores,
    ) {
        self.status = "complete";
        let sides = [base, candidate];
        let mut unchanged = self.compare_callables(sides, policy, baseline);

        if let Some(limit) = policy.duplication_minimum {
            unchanged += self.compare_duplicates(sides, limit, policy, baseline);
        }
        unchanged += self.compare_finally_exits(sides, policy);
        unchanged += self.compare_empty_handlers(sides, policy);
        unchanged += self.compare_macro_control_flow(sides, policy);
        self.unchanged = Some(unchanged);
        self.changes
            .sort_by(|left, right| left.order().cmp(&right.order()));
    }

    fn compare_callables(
        &mut self,
        sides: [&ScoredTree<'_>; 2],
        policy: &Policy,
        baseline: &BaselineScores,
    ) -> usize {
        let mut unchanged = 0;
        let mut callables = BTreeMap::<_, [Vec<_>; 2]>::new();
        for (side, tree) in sides.into_iter().enumerate() {
            for item in &tree.callables {
                callables.entry((item.rule, &item.identity)).or_default()[side].push(item);
            }
        }
        for ((rule, identity), items) in callables {
            unchanged +=
                self.compare_callable_group(rule, identity, items, sides, policy, baseline);
        }

        unchanged
    }

    fn compare_callable_group(
        &mut self,
        rule: Rule,
        identity: &Identity,
        [previous, current]: [Vec<&Callable>; 2],
        sides: [&ScoredTree<'_>; 2],
        policy: &Policy,
        baseline: &BaselineScores,
    ) -> usize {
        let Some(limit) = policy.limit(identity.language, rule) else {
            return 0;
        };
        if policy.severity(rule) == Severity::Pass {
            return 0;
        }
        let observe = |item: &Callable, side: usize| Observation {
            score: Some(item.score),
            status: (item.score > u64::from(limit))
                .then(|| complexity_status(item, sides[side].scope_counts, policy, baseline)),
            location: Location::Callable {
                identity: identity.clone(),
                name: item.name.clone(),
                range: item.range,
            },
        };
        let stable = [&previous, &current]
            .into_iter()
            .zip(sides)
            .all(|(items, tree)| {
                items.len() <= 1
                    && (!tree.scope_counts.contains_key(identity)
                        || unique(identity, tree.scope_counts))
            });
        if let ([before], [after]) = (previous.as_slice(), current.as_slice())
            && stable
        {
            let category = match callable_change(before, after, limit) {
                CallableChange::Ignored => return 0,
                CallableChange::Unchanged => return 1,
                CallableChange::Changed(category) => category,
            };
            self.changes.push(Change {
                category,
                match_status: MatchStatus::Matched,
                rule,
                limit: Some(limit),
                previous: Some(observe(before, 0)),
                current: Some(observe(after, 1)),
            });
        } else {
            self.compare_unmatched_callables([previous, current], stable, rule, limit, observe);
        }
        0
    }

    fn compare_unmatched_callables(
        &mut self,
        [previous, current]: [Vec<&Callable>; 2],
        stable: bool,
        rule: Rule,
        limit: u32,
        observe: impl Fn(&Callable, usize) -> Observation,
    ) {
        let match_status = if stable {
            MatchStatus::Unmatched
        } else {
            MatchStatus::Ambiguous
        };
        for item in previous
            .into_iter()
            .filter(|item| item.score > u64::from(limit))
        {
            self.changes.push(Change {
                category: Category::Removed,
                match_status,
                rule,
                limit: Some(limit),
                previous: Some(observe(item, 0)),
                current: None,
            });
        }
        for item in current
            .into_iter()
            .filter(|item| item.score > u64::from(limit))
        {
            self.changes.push(Change {
                category: Category::New,
                match_status,
                rule,
                limit: Some(limit),
                previous: None,
                current: Some(observe(item, 1)),
            });
        }
    }

    fn compare_finally_exits(&mut self, sides: [&ScoredTree<'_>; 2], policy: &Policy) -> usize {
        let mut exits = BTreeMap::new();
        for (side, tree) in sides.into_iter().enumerate() {
            for exit in &tree.finally_exits {
                let range = exit.range;
                let key = (
                    &exit.identity,
                    &exit.transfer,
                    range.start.line,
                    range.start.column,
                    range.end.line,
                    range.end.column,
                );
                exits.entry(key).or_insert([None; 2])[side] = Some(exit);
            }
        }
        let mut unchanged = 0;
        for [previous, current] in exits.into_values() {
            if previous.is_some() && current.is_some() {
                unchanged += 1;
                continue;
            }
            let observe = |exit: &FinallyExit| Observation {
                score: None,
                status: Some(finally_exit_status(policy)),
                location: Location::FinallyExit {
                    identity: exit.identity.clone(),
                    name: exit.name.clone(),
                    range: exit.range,
                    transfer: exit.transfer.clone(),
                    message: exit.message.to_owned(),
                },
            };
            self.changes.push(Change {
                category: if current.is_some() {
                    Category::New
                } else {
                    Category::Removed
                },
                match_status: MatchStatus::Unmatched,
                rule: Rule::FinallyExit,
                limit: None,
                previous: previous.map(observe),
                current: current.map(observe),
            });
        }
        unchanged
    }

    fn compare_empty_handlers(&mut self, sides: [&ScoredTree<'_>; 2], policy: &Policy) -> usize {
        let mut items = BTreeMap::new();
        for (side, tree) in sides.into_iter().enumerate() {
            for item in &tree.empty_handlers {
                let r = item.range;
                items
                    .entry((
                        &item.identity,
                        item.cause,
                        r.start.line,
                        r.start.column,
                        r.end.line,
                        r.end.column,
                    ))
                    .or_insert([None; 2])[side] = Some(item);
            }
        }
        let mut unchanged = 0;
        for [previous, current] in items.into_values() {
            if previous.is_some() && current.is_some() {
                unchanged += 1;
                continue;
            }
            let observe = |item: &EmptyHandler| Observation {
                score: None,
                status: Some(unscored_status(policy, Rule::EmptyHandler)),
                location: Location::EmptyHandler {
                    identity: item.identity.clone(),
                    name: item.name.clone(),
                    range: item.range,
                    cause: item.cause.to_owned(),
                    body_shape: item.body_shape.to_owned(),
                    message: item.message.to_owned(),
                },
            };
            self.changes.push(Change {
                category: if current.is_some() {
                    Category::New
                } else {
                    Category::Removed
                },
                match_status: MatchStatus::Unmatched,
                rule: Rule::EmptyHandler,
                limit: None,
                previous: previous.map(observe),
                current: current.map(observe),
            });
        }
        unchanged
    }

    fn compare_macro_control_flow(
        &mut self,
        sides: [&ScoredTree<'_>; 2],
        policy: &Policy,
    ) -> usize {
        let mut items: BTreeMap<_, [Vec<_>; 2]> = BTreeMap::new();
        for (side, tree) in sides.into_iter().enumerate() {
            for item in &tree.macro_control_flow {
                items.entry(&item.identity).or_default()[side].push(item);
            }
        }
        let mut unchanged = 0;
        for (identity, [previous, current]) in items {
            let ambiguous = sides
                .iter()
                .any(|tree| tree.scope_counts.get(identity).copied().unwrap_or_default() > 1);
            if !ambiguous && previous.len() == 1 && current.len() == 1 {
                unchanged += 1;
                continue;
            }
            let match_status = if ambiguous {
                MatchStatus::Ambiguous
            } else {
                MatchStatus::Unmatched
            };
            for item in previous {
                self.changes.push(Change {
                    category: Category::Removed,
                    match_status,
                    rule: Rule::MacroControlFlow,
                    limit: None,
                    previous: Some(macro_observation(item, policy)),
                    current: None,
                });
            }
            for item in current {
                self.changes.push(Change {
                    category: Category::New,
                    match_status,
                    rule: Rule::MacroControlFlow,
                    limit: None,
                    previous: None,
                    current: Some(macro_observation(item, policy)),
                });
            }
        }
        unchanged
    }

    fn compare_duplicates(
        &mut self,
        sides: [&ScoredTree<'_>; 2],
        limit: u32,
        policy: &Policy,
        baseline: &BaselineScores,
    ) -> usize {
        let rule = Rule::SourceDuplication;
        let observe = |found: &Match<'_>, pair: Option<&Pair>| {
            let detail = found.report();
            Observation {
                score: Some(detail.score as u64),
                status: Some(duplication_status(found, pair, policy, baseline)),
                location: Location::Duplication {
                    occurrences: detail.occurrences,
                },
            }
        };
        let mut pairs = BTreeMap::<_, [Vec<_>; 2]>::new();
        for (side, tree) in sides.into_iter().enumerate() {
            for (found, pair) in tree.matches.iter().zip(&tree.pairs) {
                if let Some(pair) = pair {
                    pairs.entry(pair).or_default()[side].push(found);
                } else {
                    let occurrence = Some(observe(found, None));
                    let (category, previous, current) = if side == 0 {
                        (Category::Removed, occurrence, None)
                    } else {
                        (Category::New, None, occurrence)
                    };
                    self.changes.push(Change {
                        category,
                        match_status: MatchStatus::Ambiguous,
                        rule,
                        limit: Some(limit),
                        previous,
                        current,
                    });
                }
            }
        }

        self.compare_duplicate_pairs(pairs, limit, observe)
    }

    fn compare_duplicate_pairs<'a>(
        &mut self,
        pairs: BTreeMap<&'a Pair, [Vec<&'a Match<'a>>; 2]>,
        limit: u32,
        observe: impl Fn(&Match<'_>, Option<&Pair>) -> Observation,
    ) -> usize {
        let rule = Rule::SourceDuplication;
        let mut unchanged = 0;
        for (pair, [previous, current]) in pairs {
            if let ([before], [after]) = (previous.as_slice(), current.as_slice()) {
                match duplicate_change(before, after) {
                    DuplicateChange::Unchanged => {
                        unchanged += 1;
                        continue;
                    }
                    DuplicateChange::Changed(category) => {
                        self.changes.push(Change {
                            category,
                            match_status: MatchStatus::Matched,
                            rule,
                            limit: Some(limit),
                            previous: Some(observe(before, Some(pair))),
                            current: Some(observe(after, Some(pair))),
                        });
                        continue;
                    }
                    DuplicateChange::Unmatched => {}
                }
            }
            let match_status = if previous.len() > 1 || current.len() > 1 {
                MatchStatus::Ambiguous
            } else {
                MatchStatus::Unmatched
            };
            for found in previous {
                self.changes.push(Change {
                    category: Category::Removed,
                    match_status,
                    rule,
                    limit: Some(limit),
                    previous: Some(observe(found, Some(pair))),
                    current: None,
                });
            }
            for found in current {
                self.changes.push(Change {
                    category: Category::New,
                    match_status,
                    rule,
                    limit: Some(limit),
                    previous: None,
                    current: Some(observe(found, Some(pair))),
                });
            }
        }
        unchanged
    }
}

enum DuplicateChange {
    Unchanged,
    Changed(Category),
    Unmatched,
}

enum CallableChange {
    Ignored,
    Unchanged,
    Changed(Category),
}

fn callable_change(before: &Callable, after: &Callable, limit: u32) -> CallableChange {
    match (
        before.score > u64::from(limit),
        after.score > u64::from(limit),
    ) {
        (false, false) => CallableChange::Ignored,
        (false, true) => CallableChange::Changed(Category::New),
        (true, false) => CallableChange::Changed(Category::Fixed),
        (true, true) if before.score == after.score => CallableChange::Unchanged,
        (true, true) if before.score < after.score => CallableChange::Changed(Category::Worsened),
        (true, true) => CallableChange::Changed(Category::Improved),
    }
}

fn duplicate_change(before: &Match<'_>, after: &Match<'_>) -> DuplicateChange {
    let before_score = before.tokens().len();
    let after_score = after.tokens().len();
    if after_score > before_score {
        if before.is_part_of(after.tokens()) {
            return DuplicateChange::Changed(Category::Worsened);
        }
    } else if after.is_part_of(before.tokens()) {
        if after_score == before_score {
            return DuplicateChange::Unchanged;
        }
        return DuplicateChange::Changed(Category::Improved);
    }
    DuplicateChange::Unmatched
}

fn macro_observation(item: &MacroControlFlow, policy: &Policy) -> Observation {
    Observation {
        score: None,
        status: Some(unscored_status(policy, Rule::MacroControlFlow)),
        location: Location::MacroControlFlow {
            identity: item.identity.clone(),
            name: item.name.clone(),
            range: item.range,
            construct: item.construct.to_owned(),
            message: item.message.to_owned(),
        },
    }
}
