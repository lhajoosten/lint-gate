use super::{Result, is_sha, optional};
use crate::committed::{self, Tree};
use crate::policy::{CONFIG_FILE, baseline_path, default_config_path};
use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};

pub fn is_object_id(sha: &str) -> bool {
    is_sha(sha, 40) || is_sha(sha, 64)
}

pub(crate) fn git(repository: &Path) -> Command {
    let mut command = Command::new("git");
    command.env_remove("GITHUB_TOKEN");
    command
        .args(["--no-optional-locks", "--no-replace-objects", "-C"])
        .arg(repository);
    command
}

pub(crate) fn output(repository: &Path, args: &[&str]) -> io::Result<Output> {
    git(repository).args(args).output()
}

pub fn path_within(workspace: &Path) -> Result<PathBuf> {
    let selection =
        env::var_os("LINT_GATE_REPOSITORY").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let repository = fs::canonicalize(workspace.join(&selection));
    if let Ok(repository) = repository
        && !selection.is_absolute()
        && repository.starts_with(workspace)
        && repository.is_dir()
    {
        return Ok(repository);
    }
    Err("repository must be a directory within GITHUB_WORKSPACE".into())
}

pub fn trusted_policy(
    workspace: &Path,
    repository: &Path,
    temporary: &Path,
    event: &str,
    base: Option<&str>,
    pr: bool,
) -> Result<PathBuf> {
    if event == "pull_request_target" {
        return Err("use the pull_request event for candidate source analysis".into());
    }
    let revision = optional("LINT_GATE_POLICY_REF");
    if let Some(directory) = optional("LINT_GATE_POLICY_DIRECTORY") {
        if revision.is_some() {
            return Err("policy-directory and policy-ref are mutually exclusive".into());
        }
        return external_policy(Path::new(&directory), workspace);
    }
    match revision.as_deref().or(base) {
        Some(revision) => {
            copy_policy(repository, revision, temporary)?;
            Ok(temporary.join(CONFIG_FILE))
        }
        None if pr => Err("pull request base SHA is unavailable".into()),
        None => Ok(default_config_path(repository)),
    }
}

fn external_policy(directory: &Path, workspace: &Path) -> Result<PathBuf> {
    if !directory.is_absolute() || !directory.is_dir() {
        return Err("policy-directory must be an existing absolute directory".into());
    }
    let directory = fs::canonicalize(directory)?;
    if directory.starts_with(workspace) {
        return Err(
            "policy-directory and its policy files must be outside GITHUB_WORKSPACE".into(),
        );
    }
    let config = default_config_path(&directory);
    for path in [&config, &baseline_path(&config)] {
        let resolved = resolve_policy_path(path, 64)?;
        if resolved.starts_with(workspace) {
            return Err(
                "policy-directory and its policy files must be outside GITHUB_WORKSPACE".into(),
            );
        }
    }
    Ok(config)
}

// Optional policy files may be absent. Resolve any existing symlink so a
// missing target inside the candidate still cannot be used as trusted policy.
fn resolve_policy_path(path: &Path, remaining: usize) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(resolved) => Ok(resolved),
        Err(error) if error.kind() == io::ErrorKind::NotFound && remaining > 0 => {
            let (Some(parent), Some(component)) = (path.parent(), path.components().next_back())
            else {
                return Err(error);
            };
            let mut parent = resolve_policy_path(parent, remaining - 1)?;
            if component == Component::ParentDir {
                parent.pop();
                return Ok(parent);
            }
            let candidate = parent.join(component.as_os_str());
            resolve_link(&candidate, &parent, remaining)
        }
        Err(error) => Err(error),
    }
}

fn resolve_link(candidate: &Path, parent: &Path, remaining: usize) -> io::Result<PathBuf> {
    match fs::read_link(candidate) {
        Ok(target) => resolve_policy_path(&parent.join(target), remaining - 1),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(candidate.to_owned())
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn copy_policy(repository: &Path, revision: &str, directory: &Path) -> Result<()> {
    if !is_object_id(revision) {
        return Err("the trusted policy revision must be a full Git object ID".into());
    }
    let tree = Tree::load(repository, revision)?;
    committed::read(repository, |reader| reader.copy_policy(&tree, directory))?;
    Ok(())
}

pub fn candidate_revision(repository: &Path) -> Option<String> {
    let head = output(repository, &["rev-parse", "--verify", "HEAD"]).ok()?;
    if !head.status.success() {
        return None;
    }
    let status = output(
        repository,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )
    .ok()?;
    if !status.status.success() || !status.stdout.is_empty() {
        return None;
    }
    Some(str::from_utf8(&head.stdout).ok()?.trim().to_owned())
}

pub fn materialize_base(repository: &Path, revision: Option<&str>, directory: &Path) -> Result<()> {
    let revision = revision
        .filter(|sha| is_object_id(sha))
        .ok_or("an exact pull request base SHA is unavailable")?;
    let tree = Tree::load(repository, revision)?;
    committed::read(repository, |reader| {
        tree.materialize(reader, directory, None)
    })?;
    Ok(())
}
