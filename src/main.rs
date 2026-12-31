mod analyzer;
mod architecture;
mod baseline_review;
mod check;
mod cognitive;
mod committed;
mod comparison;
mod contracts;
mod coverage;
mod discussion;
mod duplication;
mod empty_handler;
mod finally;
mod github;
mod grammar;
mod model;
mod policy;
mod preview;
mod scan;
mod source;
mod text;
mod timing;
#[cfg(feature = "tui")]
mod tui;

use crate::analyzer::Analysis;
use crate::baseline_review::review_baseline;
use crate::duplication::{Duplication, Match, Pair};
use crate::grammar::ANONYMOUS;
use crate::model::{
    Callable, Diagnostic, EmptyHandler, ErrorKind, FinallyExit, Identity, Position, Rule,
    SCORING_VERSION,
};
use crate::policy::{Baseline, BaselineScores, Mode, Policy, Severity};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct CoverageInput {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    base: String,
    #[arg(long)]
    candidate: String,
    #[arg(long)]
    evidence_revision: String,
    #[arg(long)]
    lcov: PathBuf,
    #[arg(long, default_value = "")]
    source_prefix: String,
}

#[derive(Subcommand)]
enum Command {
    #[command(flatten)]
    Github(GithubCommand),

    #[command(flatten)]
    Contract(contracts::Command),

    #[command(flatten)]
    Review(ReviewCommand),
    #[command(flatten)]
    Evidence(CoverageCommand),
    /// Scan an independently verified Source pull request merge commit.
    SourceScan(source::Input),
    /// Scan source and write a report to stdout.
    Scan {
        /// Include cyclomatic decision totals grouped by construct.
        #[arg(long)]
        explain: bool,
        /// Output format (JSON is the default).
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        format: OutputFormat,
        #[command(flatten)]
        settings: Settings,
        /// Optional files or directories relative to the scan root.
        paths: Vec<PathBuf>,
    },
    /// Compare full source trees under one trusted policy and return the candidate gate status.
    Compare(CompareArgs),
    /// Compare trusted and proposed policy effects on the same candidate source.
    PolicyPreview {
        /// Candidate source root.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Trusted policy file.
        #[arg(long)]
        base_config: PathBuf,
        /// Trusted baseline file.
        #[arg(long)]
        base_baseline: PathBuf,
        /// Proposed policy file.
        #[arg(long)]
        proposed_config: PathBuf,
        /// Proposed baseline file.
        #[arg(long)]
        proposed_baseline: PathBuf,
    },
    /// Write a baseline to stdout using the configured limits and selection.
    Baseline {
        #[command(flatten)]
        input: ConfigInput,
        /// Optional files or directories relative to the scan root.
        paths: Vec<PathBuf>,
    },
    /// Propose safe reductions to an existing baseline as a JSON Patch.
    BaselineReview {
        #[command(flatten)]
        settings: Settings,
    },
    /// Check configuration and its baseline without scanning source.
    Validate {
        #[command(flatten)]
        settings: Settings,
    },
}

#[derive(Subcommand)]
enum ReviewCommand {
    /// Plan one advisory discussion from trusted reporter input on stdin. Never writes to a provider.
    DiscussionPlan,
    /// Verify the committed comparison, required native engines and signed test evidence.
    Check(check::Input),
    #[cfg(feature = "tui")]
    /// Browse saved check reports without running analysis.
    Tui(tui::Input),
}

#[derive(Subcommand)]
enum CoverageCommand {
    /// Measure changed-line coverage using a consumer-produced LCOV tracefile.
    Coverage(CoverageInput),
    /// Gate source quality and changed-line coverage on the same pair of commits.
    Gate {
        #[command(flatten)]
        input: CoverageInput,
        /// Emit Actions annotations, summary and job outputs for a pull request.
        #[arg(long)]
        github: bool,
        /// Maintain the same-repository PR comment using GITHUB_TOKEN.
        #[arg(long, requires = "github")]
        comment: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum OutputFormat {
    Json,
    Text,
}

#[derive(Subcommand)]
enum GithubCommand {
    #[command(name = "github-coverage", hide = true)]
    Coverage,
    /// Scan the GitHub workspace and enforce the trusted PR base policy.
    #[command(name = "github-scan")]
    Scan {
        /// Maintain a summary on same-repository pull requests using GITHUB_TOKEN.
        #[arg(long)]
        comment: bool,
    },
    #[command(name = "github-app-report", hide = true)]
    AppReport,
    #[command(name = "github-publish", hide = true)]
    Publish,
    #[command(name = "github-prepare-conversation", hide = true)]
    PrepareConversation,
    #[command(name = "github-stage-evidence", hide = true)]
    StageEvidence,
    #[command(name = "github-rescan", hide = true)]
    Rescan { analyzer: PathBuf },
    #[command(name = "github-publish-conversation", hide = true)]
    PublishConversation,
}

#[derive(Args)]
struct ConfigInput {
    /// Source root. In compare, this is the candidate.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Policy file. Defaults to .lint-gate/policy.json or the legacy root policy.
    #[arg(long)]
    config: Option<PathBuf>,
}

impl ConfigInput {
    fn config_path(&self) -> PathBuf {
        self.config
            .clone()
            .unwrap_or_else(|| policy::default_config_path(&self.root))
    }

    fn policy(&self) -> Result<Policy, Diagnostic> {
        Policy::load(&self.config_path())
    }
}

#[derive(Args)]
struct Settings {
    #[command(flatten)]
    input: ConfigInput,
    /// Baseline file. Defaults to the baseline beside the selected policy.
    #[arg(long)]
    baseline: Option<PathBuf>,
}

impl Settings {
    fn baseline_path(&self) -> PathBuf {
        self.baseline
            .clone()
            .unwrap_or_else(|| policy::baseline_path(&self.input.config_path()))
    }

    fn baseline(&self, mode: Mode) -> Result<BaselineScores, Diagnostic> {
        if let Some(path) = &self.baseline {
            Baseline::load(path)
        } else if mode == Mode::Baseline {
            Baseline::load(&self.baseline_path())
        } else {
            Ok(BaselineScores::default())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Reported,
    Baselined,
    Blocking,
}

#[derive(Serialize)]
struct Finding {
    #[serde(flatten)]
    detail: Detail,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    severity: Severity,
    status: Status,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Detail {
    Complexity(Callable),
    Duplication(Duplication),
    FinallyExit(FinallyExit),
    EmptyHandler(EmptyHandler),
    Architecture(architecture::Finding),
}

impl Detail {
    fn location(&self) -> (&str, usize, usize, Rule) {
        let (path, Position { line, column }, rule) = match self {
            Self::Complexity(item) => (&item.identity.path, item.range.start, item.rule),
            Self::FinallyExit(item) => (&item.identity.path, item.range.start, item.rule),
            Self::EmptyHandler(item) => (&item.identity.path, item.range.start, item.rule),
            Self::Duplication(item) => (
                &item.occurrences[0].path,
                item.occurrences[0].range.start,
                item.rule,
            ),
            Self::Architecture(item) => (
                &item.path,
                Position { line: 0, column: 0 },
                Rule::SourceDuplication,
            ),
        };
        (path, line, column, rule)
    }
}

impl Status {
    fn for_mode(mode: Mode, covered: bool) -> Self {
        match mode {
            Mode::ReportOnly => Self::Reported,
            Mode::Baseline if covered => Self::Baselined,
            Mode::Strict | Mode::Baseline => Self::Blocking,
        }
    }
}

#[derive(Serialize)]
struct Report {
    format_version: u32,
    scoring_version: u32,
    mode: Option<Mode>,
    files_scanned: usize,
    files_skipped: usize,
    findings: Vec<Finding>,
    diagnostics: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comparison: Option<comparison::Comparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gate: Option<github::gate::Verdict>,
}

impl Report {
    fn new() -> Self {
        Self {
            format_version: 2,
            scoring_version: SCORING_VERSION,
            mode: None,
            files_scanned: 0,
            files_skipped: 0,
            findings: Vec::new(),
            diagnostics: Vec::new(),
            comparison: None,
            gate: None,
        }
    }

    fn set_policy(&mut self, policy: &Policy) {
        self.mode = Some(policy.mode);
        if policy.finally_exit || policy.empty_handler {
            self.format_version = 3;
        }
        if policy.architecture.is_some() {
            self.format_version = 4;
        }
    }

    fn status(&self) -> u8 {
        if let Some(gate) = &self.gate {
            return gate.code;
        }
        if !self.diagnostics.is_empty() {
            2
        } else if self
            .findings
            .iter()
            .any(|finding| matches!(finding.status, Status::Blocking))
        {
            1
        } else {
            0
        }
    }
}

fn unique(identity: &Identity, counts: &BTreeMap<Identity, usize>) -> bool {
    let mut prefix = identity.clone();
    while !prefix.scope.is_empty() {
        if prefix
            .scope
            .last()
            .is_some_and(|scope| scope.name == ANONYMOUS)
            || counts.get(&prefix) != Some(&1)
        {
            return false;
        }
        prefix.scope.pop();
    }
    true
}

fn scan(
    settings: &Settings,
    paths: &[PathBuf],
    report: &mut Report,
    validate_only: bool,
    explain: bool,
) -> Result<(), Diagnostic> {
    let policy = settings.input.policy()?;
    report.set_policy(&policy);
    let baseline = settings.baseline(policy.mode)?;
    if validate_only {
        return Ok(());
    }
    let mut scanned = scan::scan(
        &settings.input.root,
        paths,
        &policy,
        scan::Capture {
            explain,
            ..Default::default()
        },
    );
    let scored = ScoredTree::new(&mut scanned, &policy, report);
    scored.add_findings(&policy, &baseline, report);
    architecture::append(&settings.input.root, &policy, report);
    Ok(())
}

struct ScoredTree<'a> {
    finally_exits: Vec<FinallyExit>,
    empty_handlers: Vec<EmptyHandler>,
    callables: Vec<Callable>,
    scope_counts: &'a BTreeMap<Identity, usize>,
    matches: Vec<Match<'a>>,
    pairs: Vec<Option<Pair>>,
}

impl<'a> ScoredTree<'a> {
    fn new(scanned: &'a mut scan::Scan, policy: &Policy, report: &mut Report) -> Self {
        report.files_scanned = scanned.files_scanned;
        report.files_skipped = scanned.files_skipped;
        let analysis = &mut scanned.analysis;
        let matches = duplication_matches(policy, &analysis.duplication, &mut analysis.diagnostics);
        let pairs = match_pairs(&matches, &analysis.scope_counts);
        report.diagnostics = std::mem::take(&mut analysis.diagnostics);
        Self {
            finally_exits: std::mem::take(&mut analysis.finally_exits),
            empty_handlers: std::mem::take(&mut analysis.empty_handlers),
            callables: std::mem::take(&mut analysis.callables),
            scope_counts: &analysis.scope_counts,
            matches,
            pairs,
        }
    }

    fn add_findings(self, policy: &Policy, baseline: &BaselineScores, report: &mut Report) {
        for mut callable in self.callables {
            let severity = policy.severity(callable.rule);
            let Some(limit) = policy.limit(callable.identity.language, callable.rule) else {
                continue;
            };
            if severity == Severity::Pass || callable.score <= u64::from(limit) {
                continue;
            }
            let status = complexity_status(&callable, self.scope_counts, policy, baseline);
            callable
                .contributions
                .sort_by_key(|part| (part.range.start.line, part.range.start.column));
            report.findings.push(Finding {
                detail: Detail::Complexity(callable),
                limit: Some(limit),
                severity,
                status,
            });
        }
        if let Some(limit) = policy.duplication_minimum {
            let severity = policy.severity(Rule::SourceDuplication);
            for (found, pair) in self.matches.iter().zip(&self.pairs) {
                report.findings.push(Finding {
                    detail: Detail::Duplication(found.report()),
                    limit: Some(limit),
                    severity,
                    status: duplication_status(found, pair.as_ref(), policy, baseline),
                });
            }
        }
        let severity = policy.severity(Rule::FinallyExit);
        report
            .findings
            .extend(self.finally_exits.into_iter().map(|exit| Finding {
                detail: Detail::FinallyExit(exit),
                limit: None,
                severity,
                status: finally_exit_status(policy),
            }));
        let severity = policy.severity(Rule::EmptyHandler);
        report
            .findings
            .extend(self.empty_handlers.into_iter().map(|item| Finding {
                detail: Detail::EmptyHandler(item),
                limit: None,
                severity,
                status: unscored_status(policy, Rule::EmptyHandler),
            }));
        report
            .findings
            .sort_by(|left, right| left.detail.location().cmp(&right.detail.location()));
    }
}

fn finally_exit_status(policy: &Policy) -> Status {
    unscored_status(policy, Rule::FinallyExit)
}

fn unscored_status(policy: &Policy, rule: Rule) -> Status {
    if policy.severity(rule) == Severity::Warn {
        Status::Reported
    } else {
        Status::for_mode(policy.mode, false)
    }
}

fn complexity_status(
    callable: &Callable,
    scope_counts: &BTreeMap<Identity, usize>,
    policy: &Policy,
    baseline: &BaselineScores,
) -> Status {
    if policy.severity(callable.rule) == Severity::Warn {
        return Status::Reported;
    }
    let covered = policy.mode == Mode::Baseline
        && baseline
            .complexity
            .get(&callable.rule)
            .and_then(|scores| scores.get(&callable.identity))
            .and_then(|&score| score)
            .is_some_and(|score| score >= callable.score)
        && unique(&callable.identity, scope_counts);
    Status::for_mode(policy.mode, covered)
}

fn duplication_status(
    found: &Match<'_>,
    pair: Option<&Pair>,
    policy: &Policy,
    baseline: &BaselineScores,
) -> Status {
    if policy.severity(Rule::SourceDuplication) == Severity::Warn {
        return Status::Reported;
    }
    let covered =
        policy.mode == Mode::Baseline && pair.is_some_and(|pair| baseline.covers(pair, found));
    Status::for_mode(policy.mode, covered)
}

enum ArchitectureInput<'a> {
    SourceTrees { protected: bool },
    Candidate(Option<&'a Path>),
}

fn compare(
    mut settings: Settings,
    explain: bool,
    base_root: Option<&Path>,
    architecture_input: ArchitectureInput<'_>,
    comparison: &mut comparison::Comparison,
    report: &mut Report,
) -> Result<(), Diagnostic> {
    if settings.input.config.is_none() {
        let root = base_root.ok_or_else(|| {
            Diagnostic::new(
                ErrorKind::InvalidConfig,
                None,
                "compare requires a trusted --config or --base-root",
            )
        })?;
        settings.input.config = Some(policy::default_config_path(root));
    }
    let policy = settings.input.policy()?;
    report.set_policy(&policy);
    comparison.set_policy(&policy);
    let baseline = settings.baseline(policy.mode)?;
    let (mut scanned, scan_base) = scan::candidate(&settings.input.root, &policy, explain);
    let candidate = ScoredTree::new(&mut scanned, &policy, report);
    if !report.diagnostics.is_empty() {
        comparison.unavailable("candidate_analysis_failed");
    } else if let Some(root) = base_root {
        let mut base_report = Report::new();
        let mut scanned = scan_base(root);
        let base = ScoredTree::new(&mut scanned, &policy, &mut base_report);
        if base_report.diagnostics.is_empty() {
            comparison.compare(&base, &candidate, &policy, &baseline);
        } else {
            comparison.unavailable("base_analysis_failed");
            comparison.base_diagnostics = base_report.diagnostics;
        }
    } else {
        comparison.unavailable("base_root_unavailable");
    }
    candidate.add_findings(&policy, &baseline, report);
    if policy.architecture.is_some() {
        architecture::compare(
            architecture_input,
            base_root,
            &settings.input.root,
            &policy,
            comparison,
            report,
        );
    }
    if explain {
        comparison.suggest_reductions(report);
    }
    Ok(())
}

// Both providers scan committed blobs and select policy exclusively from the base.
fn committed_comparison(
    repository: &Path,
    base_revision: &str,
    candidate_revision: &str,
    architecture_input: ArchitectureInput<'_>,
) -> Result<Report, Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let trees = committed::Pair::load(repository, base_revision, candidate_revision)?;
    let policy_read = timing::span("base_policy");
    committed::read(repository, |reader| {
        reader.copy_policy(&trees.base, temp.path())
    })?;
    drop(policy_read);
    materialized_comparison(repository, &trees, architecture_input, &temp)
}

fn materialized_comparison(
    repository: &Path,
    trees: &committed::Pair,
    architecture_input: ArchitectureInput<'_>,
    temp: &tempfile::TempDir,
) -> Result<Report, Box<dyn std::error::Error>> {
    let base = temp.path().join("base");
    let root = temp.path().join("candidate");
    let materialization = timing::span("materialize_commits");
    trees.materialize(repository, &base, &root)?;
    drop(materialization);
    let settings = Settings {
        input: ConfigInput {
            root,
            config: Some(temp.path().join(policy::CONFIG_FILE)),
        },
        baseline: None,
    };
    let mut report = Report::new();
    let mut comparison = comparison::Comparison::new(
        Some(trees.base.revision.clone()),
        Some(trees.candidate.revision.clone()),
    );
    if let Err(error) = compare(
        settings,
        true,
        Some(&base),
        architecture_input,
        &mut comparison,
        &mut report,
    ) {
        comparison.unavailable("candidate_analysis_failed");
        report.diagnostics.push(error);
    }
    report.comparison = Some(comparison);
    Ok(report)
}

fn generate(
    input: &ConfigInput,
    paths: &[PathBuf],
    report: &mut Report,
) -> Result<Option<Vec<u8>>, Diagnostic> {
    let policy = input.policy()?;
    report.set_policy(&policy);
    let scan = scan::scan(&input.root, paths, &policy, Default::default());
    report.files_scanned = scan.files_scanned;
    report.files_skipped = scan.files_skipped;
    let Analysis {
        callables,
        mut diagnostics,
        scope_counts,
        duplication,
        ..
    } = scan.analysis;
    let matches = duplication_matches(&policy, &duplication, &mut diagnostics);
    report.diagnostics = diagnostics;
    if !report.diagnostics.is_empty() {
        return Ok(None);
    }
    let pairs = match_pairs(&matches, &scope_counts);
    let mut baseline = Baseline::generate(
        callables.iter().filter(|callable| {
            policy.severity(callable.rule) == Severity::Error
                && policy
                    .limit(callable.identity.language, callable.rule)
                    .is_some_and(|limit| callable.score > u64::from(limit))
                && unique(&callable.identity, &scope_counts)
        }),
        pairs.into_iter().zip(&matches).filter_map(|(pair, found)| {
            (policy.severity(Rule::SourceDuplication) == Severity::Error).then_some((pair?, found))
        }),
    )?;
    baseline.preserve_advisory(&policy::baseline_path(&input.config_path()), &policy)?;
    baseline.into_json().map(Some)
}

fn duplication_matches<'a>(
    policy: &Policy,
    sources: &'a [duplication::Source],
    diagnostics: &mut Vec<Diagnostic>,
) -> Vec<Match<'a>> {
    if let Some(limit) = policy
        .duplication_minimum
        .filter(|_| policy.active(Rule::SourceDuplication))
    {
        let _timing = timing::span("repository_matching");
        match duplication::find(sources, limit as usize) {
            Ok(matches) => return matches,
            Err(diagnostic) => diagnostics.push(diagnostic),
        }
    }
    Vec::new()
}

fn match_pairs(matches: &[Match<'_>], counts: &BTreeMap<Identity, usize>) -> Vec<Option<Pair>> {
    let _timing = timing::span("repository_matching");
    duplication::unique_pairs(matches)
        .into_iter()
        .map(|pair| pair.filter(|pair| pair.iter().all(|identity| unique(identity, counts))))
        .collect()
}

fn write_json(mut output: impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut output, value)?;
    writeln!(output)
}

fn run_coverage(command: CoverageCommand) -> io::Result<u8> {
    match command {
        CoverageCommand::Coverage(input) => coverage::run(
            &input.root,
            &input.base,
            &input.candidate,
            &input.evidence_revision,
            &input.lcov,
            &input.source_prefix,
        ),
        CoverageCommand::Gate {
            input,
            github,
            comment,
        } => Ok(github::evidence::action(|| {
            github::gate::run(input, github, comment)
        })),
    }
}

fn run_review(command: ReviewCommand) -> io::Result<u8> {
    match command {
        ReviewCommand::DiscussionPlan => discussion::run(),
        ReviewCommand::Check(input) => check::run(input),
        #[cfg(feature = "tui")]
        ReviewCommand::Tui(input) => Ok(tui::run(input)),
    }
}

fn run(command: Command) -> io::Result<u8> {
    match command {
        Command::Github(command) => Ok(run_github(command)),
        Command::Review(command) => run_review(command),
        Command::Contract(command) => contracts::run(command),
        Command::Evidence(command) => run_coverage(command),
        Command::Scan {
            explain,
            settings,
            paths,
            format,
        } => scan_output(&settings, &paths, format, false, explain),
        Command::Compare(args) => comparison_output(args),
        Command::SourceScan(input) => Ok(github::evidence::action(|| source::run(input))),
        Command::PolicyPreview {
            root,
            base_config,
            base_baseline,
            proposed_config,
            proposed_baseline,
        } => preview::run(
            &root,
            &base_config,
            &base_baseline,
            &proposed_config,
            &proposed_baseline,
        ),
        Command::Validate { settings } => {
            scan_output(&settings, &[], OutputFormat::Json, true, false)
        }
        Command::Baseline { input, paths } => baseline_output(input, paths),
        Command::BaselineReview { settings } => review_output(settings),
    }
}

fn scan_output(
    settings: &Settings,
    paths: &[PathBuf],
    format: OutputFormat,
    validate: bool,
    explain: bool,
) -> io::Result<u8> {
    let mut report = Report::new();
    if let Err(diagnostic) = scan(settings, paths, &mut report, validate, explain) {
        report.diagnostics.push(diagnostic);
    }
    report_output(&report, format)
}

#[derive(Args)]
struct CompareArgs {
    /// Include cyclomatic decision totals and suggested baseline reductions.
    #[arg(long)]
    explain: bool,
    #[command(flatten)]
    settings: Settings,
    /// Base source root and default location of the trusted policy.
    #[arg(long)]
    base_root: Option<PathBuf>,
    /// Optional base revision label for the materialized tree.
    #[arg(long)]
    base_revision: Option<String>,
    /// Optional candidate revision label for the materialized tree.
    #[arg(long)]
    candidate_revision: Option<String>,
}

fn comparison_output(args: CompareArgs) -> io::Result<u8> {
    let CompareArgs {
        settings,
        explain,
        base_root,
        base_revision,
        candidate_revision,
    } = args;
    let mut report = Report::new();
    let mut comparison = comparison::Comparison::new(base_revision, candidate_revision);
    if let Err(diagnostic) = compare(
        settings,
        explain,
        base_root.as_deref(),
        ArchitectureInput::Candidate(None),
        &mut comparison,
        &mut report,
    ) {
        comparison.unavailable("candidate_analysis_failed");
        report.diagnostics.push(diagnostic);
    }
    report.comparison = Some(comparison);
    report_output(&report, OutputFormat::Json)
}

fn report_output(report: &Report, format: OutputFormat) -> io::Result<u8> {
    match format {
        OutputFormat::Json => write_json(io::stdout().lock(), report)?,
        OutputFormat::Text => text::write(io::stdout().lock(), report)?,
    }
    Ok(report.status())
}

fn run_github(command: GithubCommand) -> u8 {
    match command {
        GithubCommand::Scan { comment } => github::scan_action(comment),
        GithubCommand::Coverage => github::coverage_action(),
        GithubCommand::AppReport => match github::app_report::normalize_action() {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("lint-gate: {error}");
                1
            }
        },
        GithubCommand::Publish => github::publisher::publish_action(),
        GithubCommand::PrepareConversation => github::publisher::conversation::prepare_action(),
        GithubCommand::PublishConversation => github::publisher::conversation::publish_action(),
        GithubCommand::StageEvidence => github::evidence::action(github::evidence::stage),
        GithubCommand::Rescan { analyzer } => {
            github::evidence::action(|| github::evidence::rescan(&analyzer))
        }
    }
}

fn baseline_output(input: ConfigInput, paths: Vec<PathBuf>) -> io::Result<u8> {
    let mut report = Report::new();
    match generate(&input, &paths, &mut report) {
        Ok(Some(baseline)) => {
            io::stdout().lock().write_all(&baseline)?;
            return Ok(0);
        }
        Ok(None) => {}
        Err(diagnostic) => report.diagnostics.push(diagnostic),
    }
    write_json(io::stderr().lock(), &report)?;
    Ok(2)
}

fn review_output(settings: Settings) -> io::Result<u8> {
    let mut report = Report::new();
    match review_baseline(&settings, &mut report) {
        Ok(Some(patch)) => {
            write_json(io::stdout().lock(), &patch)?;
            return Ok(0);
        }
        Ok(None) => {}
        Err(diagnostic) => report.diagnostics.push(diagnostic),
    }
    write_json(io::stderr().lock(), &report)?;
    Ok(2)
}

fn main() -> ExitCode {
    timing::start();
    let command = Cli::parse().command;
    let text_output = matches!(
        &command,
        Command::Scan {
            format: OutputFormat::Text,
            ..
        }
    );
    let result = run(command);
    timing::finish();
    match result {
        Ok(status) => status.into(),
        Err(error) => {
            let format = if text_output { "text" } else { "JSON" };
            eprintln!("lint-gate: could not write {format}: {error}");
            2.into()
        }
    }
}
