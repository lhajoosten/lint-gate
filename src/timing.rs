//! Optional process-local measurements. Worker stage totals may overlap in wall time.
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static TIMING: OnceLock<Option<Timing>> = OnceLock::new();

struct Timing {
    path: PathBuf,
    start: Instant,
    stages: Mutex<BTreeMap<&'static str, u128>>,
}
pub struct Span {
    name: &'static str,
    start: Option<Instant>,
}

pub fn start() {
    TIMING.get_or_init(|| {
        std::env::var_os("LINT_GATE_TIMING_FILE")
            .filter(|value| !value.is_empty())
            .map(|path| Timing {
                path: path.into(),
                start: Instant::now(),
                stages: Mutex::default(),
            })
    });
}

pub fn span(name: &'static str) -> Span {
    let start = TIMING
        .get()
        .and_then(Option::as_ref)
        .map(|_| Instant::now());
    Span { name, start }
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start
            && let Some(Some(timing)) = TIMING.get()
            && let Ok(mut stages) = timing.stages.lock()
        {
            *stages.entry(self.name).or_default() += start.elapsed().as_nanos();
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
    if let Some(Some(timing)) = TIMING.get()
        && let Ok(stages) = timing.stages.lock()
    {
        let artifact = Artifact {
            format_version: 1,
            total_ns: timing.start.elapsed().as_nanos(),
            stages_ns: &stages,
        };
        // Timing is advisory. A bad destination must not alter the gate's result.
        if let Ok(bytes) = serde_json::to_vec_pretty(&artifact) {
            let _ = std::fs::write(&timing.path, bytes);
        }
    }
}
