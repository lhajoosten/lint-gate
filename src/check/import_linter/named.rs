//! Layers and forbidden contracts can report chains. Protected modules report direct callers.
//! The producer validates the pinned TOML with tomllib before invoking the CLI.
use super::contracts::{Contract, Contracts};
use super::{
    Finding, Job, Result, Run, Severity, expect, header, module_path, next, parse_edge, source,
    statuses,
};
use std::path::Path;

pub(super) fn parse(
    job: &Job,
    run: &Run,
    tree: &Path,
    input: &mut &[&str],
) -> Result<Vec<Finding>> {
    let package = job.python_package()?;
    // Import Linter counts external modules as files when that native option is set.
    let native = job.contracts.as_ref().ok_or("missing native contracts")?;
    let dependencies = header(input, job.files.len(), native.include_external_packages)?;
    let broken = statuses(input, native.names(), run.exit_code)?;
    let context = Context {
        job,
        package,
        tree,
        native,
    };
    let findings = context.contracts(input, broken)?;
    if !input.is_empty() || (dependencies == 0 && !findings.is_empty()) {
        return Err("unrecognized Import Linter contract report".into());
    }
    Ok(findings)
}

struct Context<'a> {
    job: &'a Job,
    native: &'a Contracts,
    package: &'a str,
    tree: &'a Path,
}

impl Context<'_> {
    fn contracts(&self, input: &mut &[&str], broken: Vec<&str>) -> Result<Vec<Finding>> {
        let mut findings = Vec::new();
        for rule in broken {
            expect(input, rule)?;
            let contract = self.native.find(rule)?;
            let before = findings.len();
            while input.first().is_some_and(|s| s.ends_with(':')) {
                self.group(input, contract, &mut findings)?;
            }
            if before == findings.len() {
                return Err("missing native Python contract evidence".into());
            }
        }
        Ok(findings)
    }

    fn group(
        &self,
        input: &mut &[&str],
        rule: &Contract,
        findings: &mut Vec<Finding>,
    ) -> Result<()> {
        let title = next(input)?
            .strip_suffix(':')
            .ok_or("missing contract heading")?;
        let (from, to) = match rule {
            Contract::Protected { .. } => (
                None,
                title
                    .strip_prefix("Illegal imports of protected package ")
                    .ok_or("invalid protected module heading")?,
            ),
            _ => {
                let (from, to) = title
                    .split_once(" is not allowed to import ")
                    .ok_or("invalid Python dependency heading")?;
                (Some(from), to)
            }
        };
        if from.is_some_and(|s| !inside(s, self.package)) || !module_name(to) {
            return Err("invalid Python dependency boundary".into());
        }
        let count = findings.len();
        while input.first().is_some_and(|s| s.starts_with("- ")) {
            self.chain(input, rule, from, to, findings)?;
        }
        if findings.len() == count {
            return Err("missing native Python path".into());
        }
        Ok(())
    }

    fn chain(
        &self,
        input: &mut &[&str],
        rule: &Contract,
        from: Option<&str>,
        to: &str,
        findings: &mut Vec<Finding>,
    ) -> Result<()> {
        let (left, right, lines) = parse_edge(next(input)?)?;
        // Protected groups name only the target. Each reported importer
        // must resolve in this package and be outside the allowed callers.
        let path = module_path(self.job, left, from.unwrap_or(self.package))?;
        let locations = self.locations(&path, lines, rule)?;
        let modules = self.follow(input, left, right, rule)?;
        if !rule.permits_witness(from.unwrap_or(left), to, modules.len()) {
            return Err("witness conflicts with trusted Python contract".into());
        }
        self.target(&modules, to)?;
        for line in locations {
            let mut item = Finding::new(
                self.job,
                path.clone(),
                rule.id().into(),
                Severity::Error,
                format!("Forbidden import path {}", modules.join(" -> ")),
            )?;
            item.line = Some(line);
            item.dependency_path = modules.clone();
            findings.push(item);
        }
        Ok(())
    }

    fn follow(
        &self,
        input: &mut &[&str],
        left: &str,
        right: &str,
        rule: &Contract,
    ) -> Result<Vec<String>> {
        let mut modules = vec![left.to_owned(), right.to_owned()];
        while input
            .first()
            .is_some_and(|s| s.contains(" -> ") && !s.starts_with("- "))
        {
            let (left, right, lines) = parse_edge(next(input)?)?;
            let path = module_path(self.job, left, self.package)?;
            if modules.last().is_none_or(|s| s != left) {
                return Err("disconnected native Python import chain".into());
            }
            self.locations(&path, lines, rule)?;
            modules.push(right.to_owned());
        }
        Ok(modules)
    }

    fn target(&self, modules: &[String], to: &str) -> Result<()> {
        let last = modules.last().ok_or("missing Python target")?;
        if !inside(last, to) || !module_name(last) {
            return Err("wrong native Python import target".into());
        }
        if inside(last, self.package) {
            module_path(self.job, last, to)?;
        }
        Ok(())
    }

    fn locations(&self, path: &str, lines: &str, rule: &Contract) -> Result<Vec<usize>> {
        if lines.len() > 4096 {
            return Err("too many Python line locations".into());
        }
        let limit = source(self.tree, path)?.lines().count();
        // In 2.18 protected renders "(l.1, 2)" while layers and
        // forbidden repeat the prefix for each location, "(l.1, l.2)".
        let separator = match rule {
            Contract::Protected { .. } => ", ",
            _ => ", l.",
        };
        lines
            .strip_prefix("l.")
            .ok_or("missing Python import line")?
            .split(separator)
            .map(|number| {
                number
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=limit).contains(n))
                    .ok_or_else(|| "invalid Python import line".into())
            })
            .collect()
    }
}

pub(super) fn inside(name: &str, owner: &str) -> bool {
    name == owner || name.strip_prefix(owner).is_some_and(|s| s.starts_with('.'))
}

pub(super) fn module_name(name: &str) -> bool {
    name.split('.').all(|part| {
        part.as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
            && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    })
}
