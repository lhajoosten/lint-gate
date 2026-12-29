mod memo;
use memo::Memo;
pub(crate) use memo::candidate;
use std::thread;

use crate::analyzer::{Analysis, AnalysisOptions, analyze};
use crate::duplication;
use crate::grammar::Language;
use crate::model::{Diagnostic, ErrorKind, Rule};
use crate::policy::{MAX_FILE_BYTES, Policy, bounded_read, normal_relative_path, slash_path};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

#[derive(Default)]
pub struct Scan {
    pub files_scanned: usize,
    pub files_skipped: usize,
    pub selected_paths: Vec<PathBuf>,
    pub analysis: Analysis,
}

#[derive(Clone, Copy, Default)]
pub struct Capture {
    pub paths: bool,
    pub explain: bool,
}

pub fn scan_with_paths(root: &Path, policy: &Policy) -> Scan {
    scan(
        root,
        &[],
        policy,
        Capture {
            paths: true,
            explain: false,
        },
    )
}

pub fn scan(root: &Path, paths: &[PathBuf], policy: &Policy, capture: Capture) -> Scan {
    scan_internal(root, paths, policy, capture, Memo::Off)
}

fn scan_internal(
    root: &Path,
    paths: &[PathBuf],
    policy: &Policy,
    capture: Capture,
    memo: Memo<'_>,
) -> Scan {
    let mut scan = Scan::default();
    let root = match root.canonicalize() {
        Ok(root) if root.is_dir() => root,
        _ => {
            scan.analysis.diagnostics.push(path_error(
                ErrorKind::InvalidPath,
                root,
                "scan root must be an accessible directory",
            ));
            return scan;
        }
    };

    let active = policy.any_active();
    let files = discover_selection(&root, paths, policy, active, &mut scan.analysis.diagnostics);
    // A deliberately all-pass policy validates the selection without reading sources.
    if !active {
        return scan;
    }

    scan_files(&root, files, policy, capture, &mut scan, memo);
    if scan.files_scanned == 0
        && scan.analysis.diagnostics.is_empty()
        && !(policy.allow_empty && paths.is_empty())
    {
        scan.analysis.diagnostics.push(Diagnostic::new(
            ErrorKind::EmptyScan,
            None,
            "no regular files matched the enabled languages and path selection",
        ));
    }
    scan
}

fn discover_selection(
    root: &Path,
    paths: &[PathBuf],
    policy: &Policy,
    active: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> BTreeSet<PathBuf> {
    let _discovery = crate::timing::span("discovery");
    let mut files = BTreeSet::new();
    if paths.is_empty() {
        if active {
            discover(root, root, policy, &mut files, diagnostics);
        }
    } else {
        for path in paths.iter().collect::<BTreeSet<_>>() {
            match explicit_path(root, path) {
                Ok(full_path) if active => {
                    discover(root, &full_path, policy, &mut files, diagnostics);
                }
                Ok(_) => {}
                Err(diagnostic) => diagnostics.push(diagnostic),
            }
        }
    }
    diagnostics
        .sort_by(|left, right| (&left.path, &left.message).cmp(&(&right.path, &right.message)));
    files
}

type Budget = Option<(usize, usize)>;
type FileResult = Result<Option<Analysis>, Diagnostic>;

struct Selection {
    path: PathBuf,
    language: Language,
}

fn select(root: &Path, files: BTreeSet<PathBuf>, policy: &Policy) -> Vec<Selection> {
    files
        .into_iter()
        .filter_map(|path| {
            let relative = path
                .strip_prefix(root)
                .expect("file discovered within scan root");
            let language = Language::from_path(relative)?;
            (policy.selects(language) && policy.includes(relative))
                .then_some(Selection { path, language })
        })
        .collect()
}

fn scan_files(
    root: &Path,
    files: BTreeSet<PathBuf>,
    policy: &Policy,
    capture: Capture,
    scan: &mut Scan,
    memo: Memo<'_>,
) {
    let mut budget = policy
        .duplication_minimum
        .filter(|_| policy.active(Rule::SourceDuplication))
        .map(|_| (duplication::MAX_TOKENS, duplication::MAX_TOKEN_BYTES));
    let count = files.len();
    let selected = select(root, files, policy);
    scan.files_skipped += count - selected.len();
    if budget.is_none() && selected.len() >= 8 {
        let results = parallel(&selected, |input| {
            scan_file(root, input, policy, None, capture.explain, memo)
        });
        for (file, result) in selected.iter().zip(results) {
            scan.append(root, &file.path, result, capture.paths, &mut budget);
        }
    } else {
        // Duplication has a repository-wide token budget consumed in path order.
        for file in selected {
            let result = scan_file(root, &file, policy, budget, capture.explain, memo);
            scan.append(root, &file.path, result, capture.paths, &mut budget);
        }
    }
}

// Workers claim one input at a time. Lock only the iterator and put each
// result directly in source order. The caller also runs work, so even if
// an extra worker cannot be spawned every selected file is still analyzed.
fn parallel(
    inputs: &[Selection],
    run: impl Fn(&Selection) -> FileResult + Sync,
) -> Vec<FileResult> {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    if workers == 1 {
        return inputs.iter().map(run).collect();
    }
    let mut results = (0..inputs.len()).map(|_| None).collect::<Vec<_>>();
    let pending = std::sync::Mutex::new(inputs.iter().zip(&mut results));
    let drain = || loop {
        // Release the lock before reading or parsing the selected file.
        let next = pending.lock().expect("scan queue lock").next();
        let Some((file, slot)) = next else { break };
        *slot = Some(run(file));
    };
    thread::scope(|scope| {
        for _ in 1..workers {
            if thread::Builder::new().spawn_scoped(scope, drain).is_err() {
                break;
            }
        }
        drain();
    });
    results
        .into_iter()
        .map(|r| r.expect("assigned scan result"))
        .collect()
}

impl Scan {
    fn append(
        &mut self,
        root: &Path,
        path: &Path,
        result: FileResult,
        capture: bool,
        budget: &mut Budget,
    ) {
        match result {
            Ok(Some(result)) => {
                self.files_scanned += 1;
                capture_path(&mut self.selected_paths, root, path, capture);
                self.analysis.callables.extend(result.callables);
                self.analysis.finally_exits.extend(result.finally_exits);
                self.analysis.empty_handlers.extend(result.empty_handlers);
                self.analysis.scope_counts.extend(result.scope_counts);
                if result
                    .diagnostics
                    .iter()
                    .any(|e| e.kind == ErrorKind::DuplicationLimit)
                {
                    *budget = None;
                    self.analysis.duplication.clear();
                }
                for source in result.duplication {
                    if let Some((tokens, bytes)) = budget {
                        *tokens -= source.tokens;
                        *bytes -= source.bytes;
                        self.analysis.duplication.push(source);
                    }
                }
                self.analysis.diagnostics.extend(result.diagnostics);
            }
            Ok(None) => self.files_skipped += 1,
            Err(error) => self.analysis.diagnostics.push(error),
        }
    }
}

fn capture_path(paths: &mut Vec<PathBuf>, root: &Path, path: &Path, capture: bool) {
    if capture {
        paths.push(
            path.strip_prefix(root)
                .expect("discovered within root")
                .to_owned(),
        );
    }
}

fn explicit_path(root: &Path, path: &Path) -> Result<PathBuf, Diagnostic> {
    if path == Path::new(".") {
        return Ok(root.to_owned());
    }
    let invalid = |message| path_error(ErrorKind::InvalidPath, path, message);
    if !normal_relative_path(path) || path.components().any(|part| part.as_os_str() == ".git") {
        return Err(invalid("selection must stay inside the scan root"));
    }
    let mut full = root.to_owned();
    for part in path.components() {
        full.push(part);
        let metadata = fs::symlink_metadata(&full)
            .map_err(|error| path_error(ErrorKind::UnreadableSource, path, error.to_string()))?;
        if !metadata.is_dir() && !metadata.is_file() {
            return Err(invalid(
                "selection must be a regular file or directory without symlinks",
            ));
        }
    }
    Ok(full)
}

fn discover(
    root: &Path,
    path: &Path,
    policy: &Policy,
    files: &mut BTreeSet<PathBuf>,
    errors: &mut Vec<Diagnostic>,
) {
    for entry in WalkDir::new(path)
        .follow_root_links(false)
        .into_iter()
        .filter_entry(|entry| visit_directory(root, entry, policy))
    {
        match entry {
            Ok(entry) if !entry.file_type().is_dir() => {
                files.insert(entry.into_path());
            }
            Ok(_) => {}
            Err(error) => {
                let error_path = error.path().and_then(|path| path.strip_prefix(root).ok());
                errors.push(Diagnostic::new(
                    ErrorKind::UnreadableSource,
                    error_path.and_then(slash_path),
                    error
                        .io_error()
                        .map_or_else(|| error.to_string(), ToString::to_string),
                ));
            }
        }
    }
}

fn visit_directory(root: &Path, entry: &DirEntry, policy: &Policy) -> bool {
    let relative = entry
        .path()
        .strip_prefix(root)
        .expect("walk starts within root");
    if entry.file_name() == ".git" && !relative.as_os_str().is_empty() {
        return false;
    }
    // An explicit selection must obey the same exclusions as a full scan.
    !entry.file_type().is_dir()
        || !relative
            .ancestors()
            .any(|path| !path.as_os_str().is_empty() && policy.excludes_directory(path))
}

fn scan_file(
    root: &Path,
    input: &Selection,
    policy: &Policy,
    duplication_budget: Budget,
    explain: bool,
    memo: Memo<'_>,
) -> FileResult {
    let full_path = &input.path;
    let language = input.language;
    let path = full_path
        .strip_prefix(root)
        .expect("file selected within root");
    let error = |kind, message| path_error(kind, path, message);
    let relative_path = path;
    let path = slash_path(path)
        .ok_or_else(|| path_error(ErrorKind::InvalidEncoding, path, "path is not UTF-8"))?;
    let Some(bytes) = read_source(full_path, relative_path)? else {
        return Ok(None);
    };
    if let Some(result) = memo.take(&path, &bytes) {
        return Ok(Some(result));
    }
    let source = std::str::from_utf8(&bytes)
        .map_err(|io| error(ErrorKind::InvalidEncoding, io.to_string()))?;
    let budget =
        duplication_budget.filter(|_| policy.active_for(language, Rule::SourceDuplication));
    let result = analyze(
        &path,
        language,
        source,
        AnalysisOptions {
            duplication_budget: budget,
            explain,
            cyclomatic_enabled: policy.active_for(language, Rule::CyclomaticComplexity),
            cognitive_enabled: policy.active_for(language, Rule::CognitiveComplexity),
            finally_enabled: policy.active_for(language, Rule::FinallyExit),
            nesting_enabled: policy.active_for(language, Rule::NestingDepth),
            parameters_enabled: policy.active_for(language, Rule::ParameterCount),
            callable_lines_enabled: policy.active_for(language, Rule::CallableLines),
            empty_handler_enabled: policy.active_for(language, Rule::EmptyHandler),
        },
    )?;
    memo.save(&path, &bytes, &result);
    Ok(Some(result))
}

fn read_source(full_path: &Path, path: &Path) -> Result<Option<Vec<u8>>, Diagnostic> {
    let error = |kind, message| path_error(kind, path, message);
    let metadata = full_path
        .symlink_metadata()
        .map_err(|io| error(ErrorKind::UnreadableSource, io.to_string()))?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let canonical = full_path
        .canonicalize()
        .map_err(|io| error(ErrorKind::UnreadableSource, io.to_string()))?;
    if canonical != full_path {
        return Err(error(
            ErrorKind::InvalidPath,
            "source path changed or traverses a symlink".into(),
        ));
    }
    let reading = crate::timing::span("source_reading");
    let bytes = bounded_read(full_path, MAX_FILE_BYTES)
        .map_err(|io| error(ErrorKind::UnreadableSource, io.to_string()))?
        .ok_or_else(|| {
            error(
                ErrorKind::SourceTooLarge,
                format!("source exceeds {MAX_FILE_BYTES} bytes"),
            )
        })?;
    drop(reading);
    Ok(Some(bytes))
}

fn path_error(kind: ErrorKind, path: &Path, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(kind, Some(path.to_string_lossy().into_owned()), message)
}
