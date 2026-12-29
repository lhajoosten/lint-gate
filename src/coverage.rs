use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Component, Path};
use std::process::Command;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    mode: Mode,
    minimum: u32,
    include: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    Strict,
    ReportOnly,
}
#[derive(Serialize)]
pub(crate) struct Location {
    pub(crate) path: String,
    pub(crate) line: usize,
}
#[derive(Serialize)]
pub(crate) struct Report {
    pub(crate) status: &'static str,
    pub(crate) base: String,
    pub(crate) candidate: String,
    pub(crate) minimum: Option<u32>,
    pub(crate) covered: usize,
    pub(crate) total: usize,
    pub(crate) missed: Vec<Location>,
    pub(crate) excluded: Vec<String>,
    pub(crate) errors: Vec<String>,
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(["--no-optional-locks", "--no-replace-objects", "-C"])
        .arg(root)
        .args(args)
        .env_remove("GITHUB_TOKEN")
        .env("GIT_EXTERNAL_DIFF", "")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "Git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}
fn exact(root: &Path, id: &str) -> Result<(), String> {
    if !matches!(id.len(), 40 | 64)
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("revisions must be full lowercase Git object IDs".into());
    }
    let value = git(
        root,
        &["rev-parse", "--verify", &format!("{id}^{{commit}}")],
    )?;
    if value.strip_suffix(b"\n") != Some(id.as_bytes()) {
        return Err(format!("{id} is not an exact commit ID"));
    }
    Ok(())
}
pub(crate) fn blob(root: &Path, revision: &str, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let tree = git(
        root,
        &[
            "ls-tree",
            "-z",
            revision,
            "--",
            &format!(":(literal){name}"),
        ],
    )?;
    if !(tree.starts_with(b"100644 blob ") || tree.starts_with(b"100755 blob ")) {
        return Err(format!(
            "source is not a regular file at {revision}: {name}"
        ));
    }
    let spec = format!("{revision}:{name}");
    let size = git(root, &["cat-file", "-s", &spec])?;
    let size: u64 = std::str::from_utf8(&size)
        .map_err(|_| "invalid blob size")?
        .trim()
        .parse()
        .map_err(|_| "invalid blob size")?;
    if size > limit {
        return Err(format!("source exceeds {limit} bytes: {name}"));
    }
    git(root, &["cat-file", "blob", &spec])
}
fn globs(patterns: &[String]) -> Result<GlobSet, String> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(pattern).map_err(|e| e.to_string())?);
    }
    builder.build().map_err(|e| e.to_string())
}
fn path(value: &str) -> Result<String, String> {
    let p = Path::new(value);
    if p.components().next().is_none() || p.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("invalid source path: {value:?}"));
    }
    Ok(value.to_owned())
}
fn trace(bytes: &[u8], prefix: &str) -> Result<BTreeMap<String, BTreeMap<usize, bool>>, String> {
    let mut files: BTreeMap<String, BTreeMap<usize, bool>> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut checksums = BTreeMap::new();
    for line in std::str::from_utf8(bytes)
        .map_err(|_| "LCOV is not UTF-8")?
        .lines()
    {
        if let Some(value) = line.strip_prefix("SF:") {
            let name = trace_source(value, prefix, current.is_some())?;
            files.entry(name.clone()).or_default();
            current = Some(name);
        } else if let Some(value) = line.strip_prefix("DA:") {
            let name = current.as_ref().ok_or("LCOV DA outside source record")?;
            trace_line(value, name, &mut files, &mut checksums)?;
        } else if line == "end_of_record" && current.take().is_none() {
            return Err("LCOV record ends without source".into());
        }
    }
    if current.is_some() {
        return Err("unterminated LCOV source record".into());
    }
    Ok(files)
}
fn trace_source(value: &str, prefix: &str, nested: bool) -> Result<String, String> {
    if nested {
        return Err("nested LCOV source record".into());
    }
    let value = value
        .strip_prefix(prefix)
        .ok_or_else(|| format!("LCOV path does not match source prefix: {value:?}"))?;
    path(value)
}
fn trace_line<'a>(
    value: &'a str,
    name: &String,
    files: &mut BTreeMap<String, BTreeMap<usize, bool>>,
    checksums: &mut BTreeMap<(String, usize), &'a str>,
) -> Result<(), String> {
    let mut fields = value.split(',');
    let number: usize = fields
        .next()
        .ok_or("missing line number")?
        .parse()
        .map_err(|_| "invalid LCOV line number")?;
    let hits: u64 = fields
        .next()
        .ok_or("missing hit count")?
        .parse()
        .map_err(|_| "invalid LCOV hit count")?;
    if number == 0 {
        return Err("LCOV line number must be positive".into());
    }
    if let Some(checksum) = fields.next() {
        if checksum.is_empty() || fields.next().is_some() {
            return Err("invalid LCOV line checksum".into());
        }
        let key = (name.clone(), number);
        if checksums
            .get(&key)
            .is_some_and(|previous| *previous != checksum)
        {
            return Err(format!("conflicting LCOV checksums for {name}:{number}"));
        }
        checksums.insert(key, checksum);
    }
    files
        .get_mut(name)
        .unwrap()
        .entry(number)
        .and_modify(|hit| *hit |= hits > 0)
        .or_insert(hits > 0);
    Ok(())
}
fn evaluate(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &str,
    lcov: &Path,
    prefix: &str,
    report: &mut Report,
) -> Result<bool, String> {
    validate_revisions(root, base, candidate, evidence)?;
    let policy = load_coverage_policy(root, base)?;
    report.minimum = Some(policy.minimum);
    let include = globs(&policy.include)?;
    let exclude = globs(&policy.exclude)?;
    let files = trace(
        &crate::policy::bounded_read(lcov, 64 * 1024 * 1024)
            .map_err(|e| format!("cannot read LCOV: {e}"))?
            .ok_or("LCOV exceeds 64 MiB")?,
        prefix,
    )?;
    scan_changes(root, base, candidate, &include, &exclude, &files, report)?;
    Ok(policy.mode == Mode::Strict
        && report.total > 0
        && (report.covered as u128) * 100 < (report.total as u128) * (policy.minimum as u128))
}
pub(crate) fn validate_revisions(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &str,
) -> Result<(), String> {
    exact(root, base)?;
    exact(root, candidate)?;
    git(root, &["merge-base", "--is-ancestor", base, candidate]).map_err(|_| {
        "base must be an ancestor of candidate; test the current PR merge commit".to_string()
    })?;
    if evidence != candidate {
        return Err("producer revision does not match candidate".into());
    }
    Ok(())
}
fn load_coverage_policy(root: &Path, base: &str) -> Result<Policy, String> {
    let policy_bytes = blob(root, base, ".lint-gate-coverage.json", 4 * 1024 * 1024)?;
    parse_policy(&policy_bytes)
}

pub(crate) fn validate_required(policy_bytes: &[u8]) -> Result<(), String> {
    let policy = parse_policy(policy_bytes)?;
    if policy.mode != Mode::Strict {
        return Err("required coverage policy must be strict".into());
    }
    globs(&policy.include)?;
    globs(&policy.exclude)?;
    Ok(())
}

fn parse_policy(policy_bytes: &[u8]) -> Result<Policy, String> {
    if policy_bytes.len() > 4 * 1024 * 1024 {
        return Err("coverage policy too large".into());
    }
    let policy: Policy = serde_json::from_slice(policy_bytes)
        .map_err(|e| format!("invalid trusted coverage policy: {e}"))?;
    if policy.minimum > 100 || policy.include.is_empty() {
        return Err(
            "coverage policy requires a minimum in 0..=100 and a nonempty include list".into(),
        );
    }
    Ok(policy)
}
fn scan_changes(
    root: &Path,
    base: &str,
    candidate: &str,
    include: &GlobSet,
    exclude: &GlobSet,
    files: &BTreeMap<String, BTreeMap<usize, bool>>,
    report: &mut Report,
) -> Result<(), String> {
    let names = git(
        root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
            "--name-status",
            "-z",
            base,
            candidate,
            "--",
        ],
    )?;
    for change in parse_changes(&names)? {
        if change.status.starts_with(b"D") {
            continue;
        }
        if !include.is_match(&change.name) || exclude.is_match(&change.name) {
            report.excluded.push(change.name);
            continue;
        }
        scan_changed_file(root, base, candidate, &change, files, report)?;
    }
    Ok(())
}
struct ChangedFile {
    status: Vec<u8>,
    old: String,
    name: String,
}
fn parse_changes(names: &[u8]) -> Result<Vec<ChangedFile>, String> {
    let mut result = Vec::new();
    let mut parts = names.split(|b| *b == 0);
    while let Some(status) = parts.next().filter(|v| !v.is_empty()) {
        let old = parts.next().ok_or("invalid Git name-status")?;
        let renamed = status.starts_with(b"R") || status.starts_with(b"C");
        let new = if renamed {
            parts.next().ok_or("invalid Git rename")?
        } else {
            old
        };
        let old = std::str::from_utf8(old).map_err(|_| "non-UTF-8 Git path")?;
        let name = path(std::str::from_utf8(new).map_err(|_| "non-UTF-8 Git path")?)?;
        result.push(ChangedFile {
            status: status.to_vec(),
            old: old.to_owned(),
            name,
        });
    }
    Ok(result)
}
fn scan_changed_file(
    root: &Path,
    base: &str,
    candidate: &str,
    change: &ChangedFile,
    files: &BTreeMap<String, BTreeMap<usize, bool>>,
    report: &mut Report,
) -> Result<(), String> {
    let ChangedFile { status, old, name } = change;
    let entries = files
        .get(name)
        .ok_or_else(|| format!("selected changed file missing from LCOV: {name}"))?;
    let source = blob(root, candidate, name, 64 * 1024 * 1024)?;
    let line_count = if source.is_empty() {
        0
    } else {
        source.split(|b| *b == b'\n').count() - usize::from(source.ends_with(b"\n"))
    };
    if entries.keys().any(|line| *line > line_count) {
        return Err(format!("LCOV line outside candidate source: {name}"));
    }
    let diff = source_diff(root, base, status, old, name, source)?;
    let changed = changed_lines(&diff, entries)?;
    for line in changed {
        if let Some(hit) = entries.get(&line) {
            report.total += 1;
            if *hit {
                report.covered += 1;
            } else {
                report.missed.push(Location {
                    path: name.clone(),
                    line,
                });
            }
        }
    }
    Ok(())
}
fn source_diff(
    root: &Path,
    base: &str,
    status: &[u8],
    old: &str,
    name: &str,
    source: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let previous = if status.starts_with(b"A") {
        Vec::new()
    } else {
        blob(root, base, old, 64 * 1024 * 1024)?
    };
    let temporary = tempfile::tempdir().map_err(|e| e.to_string())?;
    let before = temporary.path().join("before");
    let after = temporary.path().join("after");
    std::fs::write(&before, previous).map_err(|e| e.to_string())?;
    std::fs::write(&after, source).map_err(|e| e.to_string())?;
    let output = Command::new("git")
        .args([
            "-c",
            "diff.algorithm=myers",
            "-c",
            "diff.indentHeuristic=false",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--unified=0",
            "--inter-hunk-context=0",
            "--no-color",
            "--",
        ])
        .arg(&before)
        .arg(&after)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GIT_DIFF_OPTS")
        .env("GIT_EXTERNAL_DIFF", "")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|e| e.to_string())?;
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err("cannot diff candidate source".into());
    }
    let diff = std::str::from_utf8(&output.stdout).map_err(|_| "non-UTF-8 diff")?;
    if diff
        .lines()
        .any(|line| line.starts_with("Binary files ") || line == "GIT binary patch")
    {
        return Err(format!("binary diff for selected file: {name}"));
    }
    Ok(output.stdout)
}
fn changed_lines(
    diff: &[u8],
    entries: &BTreeMap<usize, bool>,
) -> Result<std::collections::BTreeSet<usize>, String> {
    let diff = std::str::from_utf8(diff).map_err(|_| "non-UTF-8 diff")?;
    let mut changed = std::collections::BTreeSet::new();
    for line in diff.lines().filter(|line| line.starts_with("@@ ")) {
        let range = line
            .split_whitespace()
            .nth(2)
            .ok_or("invalid diff hunk")?
            .strip_prefix('+')
            .ok_or("invalid diff range")?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start: usize = start.parse().map_err(|_| "invalid diff start")?;
        let count: usize = count.parse().map_err(|_| "invalid diff length")?;
        let end = start.checked_add(count).ok_or("diff line overflow")?;
        changed.extend(entries.range(start..end).map(|(&line, _)| line));
    }
    Ok(changed)
}
pub fn run(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &str,
    lcov: &Path,
    prefix: &str,
) -> io::Result<u8> {
    let (report, code) = calculate(root, base, candidate, evidence, lcov, prefix);
    serde_json::to_writer_pretty(io::stdout().lock(), &report)?;
    writeln!(io::stdout().lock())?;
    Ok(code)
}
pub(crate) fn calculate(
    root: &Path,
    base: &str,
    candidate: &str,
    evidence: &str,
    lcov: &Path,
    prefix: &str,
) -> (Report, u8) {
    let mut report = Report {
        status: "incomplete",
        base: base.into(),
        candidate: candidate.into(),
        minimum: None,
        covered: 0,
        total: 0,
        missed: vec![],
        excluded: vec![],
        errors: vec![],
    };
    let code = match evaluate(root, base, candidate, evidence, lcov, prefix, &mut report) {
        Ok(block) => {
            report.status = if report.total == 0 {
                "not_applicable"
            } else if block {
                "blocking"
            } else {
                "passed"
            };
            u8::from(block)
        }
        Err(error) => {
            report.errors.push(error);
            2
        }
    };
    (report, code)
}

#[cfg(test)]
mod tests {
    use super::trace;

    #[test]
    fn trace_merges_suites_and_maps_paths() {
        let files = trace(b"SF:/build/src/a.rs\nDA:2,0\nend_of_record\nSF:/build/src/a.rs\nDA:2,3\nend_of_record\n", "/build/").unwrap();
        assert!(files["src/a.rs"][&2]);
        assert!(trace(b"SF:/build/../a.rs\nDA:1,1\nend_of_record\n", "/build/").is_err());
        assert!(trace(b"SF:/other/a.rs\nDA:1,1\nend_of_record\n", "/build/").is_err());
        assert!(trace(b"SF:a.rs\nDA:0,1\nend_of_record\n", "").is_err());
        assert!(
            trace(
                b"SF:a.rs\nDA:1,1,abc\nend_of_record\nSF:a.rs\nDA:1,1,def\nend_of_record\n",
                ""
            )
            .is_err()
        );
    }
}
