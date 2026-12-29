//! Comparison-local file results. No input from a prior invocation or another policy.
use super::{Analysis, Capture, Policy, Scan, scan_internal};
use crate::model::Rule;
use ring::digest::{self, Digest};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

type Entries = Mutex<BTreeMap<String, (Digest, Analysis)>>;

#[derive(Clone, Copy)]
pub(super) enum Memo<'a> {
    Off,
    Store(&'a Entries),
    Reuse(&'a Entries),
}

/// A comparison uses one immutable policy, parser build and process. The relative
/// path fixes the grammar. Each side independently selects and reads every file.
/// Never reuse budget-sensitive duplicate tokens, cross-file matches or verdicts.
pub(crate) fn candidate<'p>(
    root: &Path,
    policy: &'p Policy,
    explain: bool,
) -> (Scan, impl FnOnce(&Path) -> Scan + 'p) {
    let eligible =
        !(policy.duplication_minimum.is_some() && policy.active(Rule::SourceDuplication));
    let entries = eligible.then(Entries::default);
    let memo = entries.as_ref().map_or(Memo::Off, Memo::Store);
    let result = scan_internal(
        root,
        &[],
        policy,
        Capture {
            explain,
            paths: false,
        },
        memo,
    );
    (result, move |base| {
        let memo = entries.as_ref().map_or(Memo::Off, Memo::Reuse);
        scan_internal(base, &[], policy, Capture::default(), memo)
    })
}

impl Memo<'_> {
    pub fn take(self, path: &str, bytes: &[u8]) -> Option<Analysis> {
        let Self::Reuse(entries) = self else {
            return None;
        };
        let (expected, result) = entries.lock().ok()?.remove(path)?;
        if expected.as_ref() != digest::digest(&digest::SHA256, bytes).as_ref() {
            return None;
        }
        Some(result)
    }

    pub fn save(self, path: &str, bytes: &[u8], result: &Analysis) {
        let Self::Store(entries) = self else { return };
        if !result.diagnostics.is_empty() || !result.duplication.is_empty() {
            return;
        }
        let saved = Analysis {
            callables: result
                .callables
                .iter()
                .map(|callable| crate::model::Callable {
                    rule: callable.rule,
                    identity: callable.identity.clone(),
                    name: callable.name.clone(),
                    range: callable.range,
                    score: callable.score,
                    contributions: Vec::new(),
                })
                .collect(),
            finally_exits: result.finally_exits.clone(),
            empty_handlers: result.empty_handlers.clone(),
            scope_counts: result.scope_counts.clone(),
            ..Analysis::default()
        };
        let hash = digest::digest(&digest::SHA256, bytes);
        if let Ok(mut entries) = entries.lock() {
            entries.insert(path.into(), (hash, saved));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn miss_on_move_content_change_or_corrupt_digest() {
        let entries = Entries::default();
        let store = Memo::Store(&entries);
        let reuse = Memo::Reuse(&entries);
        let result = Analysis::default();
        store.save("test.rs", b"x", &result);
        assert!(reuse.take("renamed.rs", b"x").is_none());
        assert!(reuse.take("test.rs", b"y").is_none());
        store.save("test.rs", b"x", &result);
        entries.lock().unwrap().get_mut("test.rs").unwrap().0 =
            digest::digest(&digest::SHA256, b"corrupt");
        assert!(reuse.take("test.rs", b"x").is_none());
        store.save("test.rs", b"x", &result);
        assert!(reuse.take("test.rs", b"x").is_some());
        assert!(reuse.take("test.rs", b"x").is_none());
    }
}
