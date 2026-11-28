//! Optional, process-local measurements. Stage totals are accumulated across files and scans.
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

thread_local! {
    static TIMING: RefCell<Option<Timing>> = RefCell::new(std::env::var_os("LINT_GATE_TIMING_FILE").filter(|p| !p.is_empty()).map(|path| Timing {
        path: path.into(), start: Instant::now(), stages: BTreeMap::new(),
    }));
}
struct Timing {
    path: PathBuf,
    start: Instant,
    stages: BTreeMap<&'static str, u128>,
}
pub struct Span {
    name: &'static str,
    start: Option<Instant>,
}
pub fn start() {
    TIMING.with(|_| {});
}
pub fn span(name: &'static str) -> Span {
    let start = TIMING.with(|timing| timing.borrow().as_ref().map(|_| Instant::now()));
    Span { name, start }
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            TIMING.with(|timing| {
                if let Some(timing) = timing.borrow_mut().as_mut() {
                    *timing.stages.entry(self.name).or_default() += start.elapsed().as_nanos();
                }
            });
        }
    }
}
#[derive(Serialize)]
struct Artifact<'a> {
    format_version: u32,
    total_ns: u128,
    stages_ns: &'a BTreeMap<&'static str, u128>,
}
pub fn finish() {
    TIMING.with(|timing| {
        if let Some(timing) = timing.borrow().as_ref() {
            let artifact = Artifact {
                format_version: 1,
                total_ns: timing.start.elapsed().as_nanos(),
                stages_ns: &timing.stages,
            };
            // Timing is advisory: a bad destination must not alter the gate's result.
            if let Ok(bytes) = serde_json::to_vec_pretty(&artifact) {
                let _ = std::fs::write(&timing.path, bytes);
            }
        }
    });
}
