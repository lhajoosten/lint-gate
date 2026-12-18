use crate::analyzer::Analysis;
use crate::duplication::{Match, Pair};
use crate::model::{Callable, Diagnostic, Identity, Rule};
use crate::policy::{Baseline, DuplicationEntry, Entry, Policy, Severity};
use crate::{Report, Settings, duplication_matches, match_pairs, scan, unique};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Serialize)]
pub(crate) struct PatchOperation {
    op: &'static str,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<serde_json::Value>,
}

impl PatchOperation {
    fn replace(path: String, value: serde_json::Value) -> Self {
        Self {
            op: "replace",
            path,
            value: Some(value),
        }
    }

    fn remove(path: String) -> Self {
        Self {
            op: "remove",
            path,
            value: None,
        }
    }
}

pub(crate) fn review_baseline(
    settings: &Settings,
    report: &mut Report,
) -> Result<Option<Vec<PatchOperation>>, Diagnostic> {
    let policy = settings.input.policy()?;
    report.set_policy(&policy);
    let baseline = Baseline::read(&settings.baseline_path())?;
    let scanned = scan::scan(&settings.input.root, &[], &policy, Default::default());
    report.files_scanned = scanned.files_scanned;
    report.files_skipped = scanned.files_skipped;
    let Analysis {
        callables,
        mut diagnostics,
        scope_counts,
        duplication,
        ..
    } = scanned.analysis;
    let matches = duplication_matches(&policy, &duplication, &mut diagnostics);
    report.diagnostics = diagnostics;
    if !report.diagnostics.is_empty() {
        return Ok(None);
    }

    let mut operations = Vec::new();
    review_complexity(
        &baseline,
        &policy,
        &callables,
        &scope_counts,
        &mut operations,
    );
    review_duplicates(&baseline, &policy, &matches, &scope_counts, &mut operations);
    operations.sort_by_key(patch_order);
    Ok(Some(operations))
}

fn review_complexity(
    baseline: &Baseline,
    policy: &Policy,
    callables: &[Callable],
    scope_counts: &BTreeMap<Identity, usize>,
    operations: &mut Vec<PatchOperation>,
) {
    let mut entry_indices = BTreeMap::<_, Vec<usize>>::new();
    for (index, entry) in baseline.entries.iter().enumerate() {
        entry_indices
            .entry((entry.rule, &entry.identity))
            .or_default()
            .push(index);
    }
    let current: BTreeMap<_, _> = callables
        .iter()
        .map(|callable| ((callable.rule, &callable.identity), callable.score))
        .collect();
    for ((rule, identity), indices) in entry_indices {
        let index = indices[0];
        operations.extend(review_complexity_entry(
            &baseline.entries[index],
            index,
            indices.len(),
            current.get(&(rule, identity)).copied(),
            policy,
            scope_counts,
        ));
    }
}

fn review_complexity_entry(
    entry: &Entry,
    index: usize,
    count: usize,
    score: Option<u64>,
    policy: &Policy,
    scope_counts: &BTreeMap<Identity, usize>,
) -> Option<PatchOperation> {
    let Entry { rule, identity, .. } = entry;
    let Some(limit) = policy
        .limit(identity.language, *rule)
        .filter(|_| policy.severity(*rule) == Severity::Error)
    else {
        eprintln!(
            "baseline-review: deferred inactive complexity rule {rule:?} for {}",
            identity.path
        );
        return None;
    };
    if !policy.includes(Path::new(&identity.path)) {
        eprintln!(
            "baseline-review: deferred complexity entry outside policy selection for {}",
            identity.path
        );
        return None;
    }
    if count != 1 {
        eprintln!(
            "baseline-review: deferred ambiguous complexity entries for {} ({:?})",
            identity.path, identity.scope
        );
        return None;
    }
    match (score, unique(identity, scope_counts)) {
        (Some(score), true) if score <= u64::from(limit) => {
            Some(PatchOperation::remove(format!("/entries/{index}")))
        }
        (Some(score), true) if score < entry.score => Some(PatchOperation::replace(
            format!("/entries/{index}/score"),
            serde_json::json!(score),
        )),
        (None, _) if !scope_counts.contains_key(identity) => {
            Some(PatchOperation::remove(format!("/entries/{index}")))
        }
        (Some(score), true) => {
            eprintln!(
                "baseline-review: preserved unchanged or worsened callable {} ({:?}) at score {}",
                identity.path, identity.scope, score
            );
            None
        }
        _ => {
            eprintln!(
                "baseline-review: deferred ambiguous callable identity for {} ({:?})",
                identity.path, identity.scope
            );
            None
        }
    }
}

fn review_duplicates(
    baseline: &Baseline,
    policy: &Policy,
    matches: &[Match<'_>],
    scope_counts: &BTreeMap<Identity, usize>,
    operations: &mut Vec<PatchOperation>,
) {
    let mut found_by_pair: BTreeMap<Pair, Vec<(&Match<'_>, usize)>> = BTreeMap::new();
    for (found, pair) in matches.iter().zip(match_pairs(matches, scope_counts)) {
        if let Some(pair) = pair {
            found_by_pair
                .entry(pair)
                .or_default()
                .push((found, found.report().score));
        }
    }
    let mut counts = BTreeMap::<Pair, usize>::new();
    for entry in &baseline.duplication_entries {
        *counts.entry(ordered_pair(entry)).or_default() += 1;
    }
    for (index, entry) in baseline.duplication_entries.iter().enumerate() {
        if !reviewable_duplicate(entry, policy) {
            continue;
        }
        let pair = ordered_pair(entry);
        if counts.get(&pair) != Some(&1) {
            eprintln!(
                "baseline-review: deferred duplicate baseline entries for {} and {}",
                pair[0].path, pair[1].path
            );
            continue;
        }
        if let Some(found) = found_by_pair.get(&pair) {
            review_observed_duplicate(entry, &pair, index, found, operations);
        } else {
            operations.extend(review_absent_duplicate(
                entry,
                &pair,
                index,
                matches,
                scope_counts,
            ));
        }
    }
}

fn ordered_pair(entry: &DuplicationEntry) -> Pair {
    let mut pair = entry.occurrences.clone();
    pair.sort();
    pair
}

fn reviewable_duplicate(entry: &DuplicationEntry, policy: &Policy) -> bool {
    let [first, second] = &entry.occurrences;
    let reason = if policy.severity(Rule::SourceDuplication) != Severity::Error
        || policy.duplication_minimum.is_none()
    {
        "inactive duplication rule for"
    } else if !entry
        .occurrences
        .iter()
        .all(|identity| Rule::SourceDuplication.supports(identity.language))
    {
        "duplication entry for unsupported language at"
    } else if !entry
        .occurrences
        .iter()
        .all(|identity| policy.includes(Path::new(&identity.path)))
    {
        "duplication entry outside policy selection for"
    } else {
        return true;
    };
    eprintln!(
        "baseline-review: deferred {reason} {} and {}",
        first.path, second.path
    );
    false
}

fn review_observed_duplicate(
    entry: &DuplicationEntry,
    pair: &Pair,
    index: usize,
    found: &[(&Match<'_>, usize)],
    operations: &mut Vec<PatchOperation>,
) {
    match found {
        [(found, score)]
            if *score < entry.score
                && found.is_part_of(entry.tokens.iter().map(String::as_str)) =>
        {
            let tokens: Vec<_> = found.tokens().map(str::to_owned).collect();
            operations.push(PatchOperation::replace(
                format!("/duplication_entries/{index}/score"),
                serde_json::json!(tokens.len()),
            ));
            operations.push(PatchOperation::replace(
                format!("/duplication_entries/{index}/tokens"),
                serde_json::json!(tokens),
            ));
        }
        [(_, score)] => eprintln!(
            "baseline-review: preserved unchanged, worsened, or rewritten duplication match for {} and {} (score {})",
            pair[0].path, pair[1].path, score
        ),
        other if other.len() > 1 => eprintln!(
            "baseline-review: deferred ambiguous duplication match for {} and {}",
            pair[0].path, pair[1].path
        ),
        _ => {}
    }
}

fn review_absent_duplicate(
    entry: &DuplicationEntry,
    pair: &Pair,
    index: usize,
    matches: &[Match<'_>],
    scope_counts: &BTreeMap<Identity, usize>,
) -> Option<PatchOperation> {
    if matches
        .iter()
        .any(|found| overlaps_duplicate(entry, pair, found))
    {
        eprintln!(
            "baseline-review: deferred ambiguous or overlapping duplication match for {} and {}",
            pair[0].path, pair[1].path
        );
        return None;
    }
    if entry.occurrences.iter().all(|identity| {
        !scope_counts.keys().any(|candidate| {
            candidate.path == identity.path && candidate.scope.starts_with(&identity.scope)
        }) || unique(identity, scope_counts)
    }) {
        return Some(PatchOperation::remove(format!(
            "/duplication_entries/{index}"
        )));
    }
    eprintln!(
        "baseline-review: deferred duplication entry with ambiguous identities for {} and {}",
        pair[0].path, pair[1].path
    );
    None
}

fn overlaps_duplicate(entry: &DuplicationEntry, pair: &Pair, found: &Match<'_>) -> bool {
    let anchors = found.anchors();
    (anchors.iter().any(|anchor| anchor.is_none())
        && found.report().occurrences.iter().any(|occurrence| {
            entry
                .occurrences
                .iter()
                .any(|identity| identity.path == occurrence.path)
        }))
        || anchors
            .iter()
            .flatten()
            .any(|identity| pair.iter().any(|known| known == *identity))
}

fn patch_order(operation: &PatchOperation) -> (usize, std::cmp::Reverse<usize>, u8, String) {
    let parts: Vec<_> = operation.path.trim_start_matches('/').split('/').collect();
    let array = if parts[0] == "entries" { 0 } else { 1 };
    let index = parts[1].parse::<usize>().unwrap_or(0);
    let field = if operation.op == "remove" {
        0
    } else if parts.len() > 2 && parts[2] == "score" {
        1
    } else {
        2
    };
    (
        array,
        std::cmp::Reverse(index),
        field,
        operation.path.clone(),
    )
}
