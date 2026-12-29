//! Immutable commit inventories shared by provider comparisons and native checks.
//! Read Git blobs directly. Checkout filters, attributes and replacement objects
//! must never change input bytes or policy selection.
use crate::{github::repository, policy};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Component, Path};
use std::process::{ChildStdin, ChildStdout, Stdio};

type Result<T> = std::result::Result<T, String>;

#[derive(PartialEq)]
enum Entry {
    Blob(String),
    Directory,
    Other,
}

pub struct Tree {
    pub revision: String,
    entries: BTreeMap<Vec<u8>, Entry>,
}

pub struct Pair {
    pub base: Tree,
    pub candidate: Tree,
}

pub fn safe_path(path: &str) -> bool {
    !path.starts_with('-')
        && !path.contains('\\')
        && !path.contains(':')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".." | ".git" | "node_modules" | ".venv"))
}

impl Tree {
    pub fn load(root: &Path, revision: &str) -> Result<Self> {
        if !repository::is_object_id(revision) {
            return Err("a full Git object ID is required".into());
        }
        // Git 2.43 does not support %(objectmode) in cat-file. Include trees
        // explicitly to distinguish a directory at a policy path from absence.
        let commit = format!("{revision}^{{commit}}");
        let output = repository::output(root, &["ls-tree", "-r", "-z", "-t", &commit, "--"])
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "cannot enumerate committed inputs at {revision}; check out with fetch-depth: 0"
            ));
        }
        let mut entries = BTreeMap::new();
        let mut rows = output.stdout.split(|byte| *byte == 0);
        if rows.next_back() != Some(&[][..]) {
            return Err("truncated Git tree".into());
        }
        for row in rows {
            let (path, entry) = entry(row)?;
            if entries.insert(path.to_vec(), entry).is_some() {
                return Err("duplicate Git path".into());
            }
        }
        Ok(Self {
            revision: revision.to_owned(),
            entries,
        })
    }

    pub fn inventory(&self) -> Result<BTreeSet<String>> {
        let mut files = BTreeSet::new();
        for (name, entry) in &self.entries {
            if *entry == Entry::Directory {
                continue;
            }
            let path = str::from_utf8(name).map_err(|_| "non-UTF-8 Git path")?;
            if !matches!(entry, Entry::Blob(_)) || !safe_path(path) {
                return Err(format!(
                    "unsupported Git input {path:?} (expected a regular file)"
                ));
            }
            files.insert(path.to_owned());
        }
        Ok(files)
    }

    pub fn materialize(
        &self,
        reader: &mut Reader,
        directory: &Path,
        previous: Option<(&Tree, &Path)>,
    ) -> Result<()> {
        fs::create_dir(directory).map_err(|e| e.to_string())?;
        for (name, entry) in &self.entries {
            let Entry::Blob(object) = entry else { continue };
            let relative = relative_path(name)?;
            let target = directory.join(relative);
            fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
            let mut file = fs::File::create_new(target).map_err(|e| e.to_string())?;
            if let Some((tree, base)) = previous
                && tree.entries.get(name) == Some(entry)
            {
                // Both trees are private and no analyzer has run yet. Use an
                // independent copy so that no writable inode crosses revisions.
                let mut from = fs::File::open(base.join(relative)).map_err(|e| e.to_string())?;
                io::copy(&mut from, &mut file).map_err(|e| e.to_string())?;
            } else {
                reader.transfer(object, file, u64::MAX)?;
            }
        }
        Ok(())
    }
}

fn entry(row: &[u8]) -> Result<(&[u8], Entry)> {
    let tab = row
        .iter()
        .position(|byte| *byte == b'\t')
        .ok_or("invalid Git tree entry")?;
    let (metadata, path) = (&row[..tab], &row[tab + 1..]);
    let metadata = str::from_utf8(metadata).map_err(|_| "invalid Git tree metadata")?;
    let (mode, object) = metadata.rsplit_once(' ').ok_or("missing Git object ID")?;
    if path.is_empty() || !repository::is_object_id(object) {
        return Err("invalid Git path or object ID".into());
    }
    let entry = match mode {
        "100644 blob" | "100755 blob" => Entry::Blob(object.to_owned()),
        "040000 tree" => Entry::Directory,
        "120000 blob" | "160000 commit" => Entry::Other,
        _ => return Err("invalid Git tree metadata".into()),
    };
    Ok((path, entry))
}

fn relative_path(name: &[u8]) -> Result<&Path> {
    if name
        .split(|byte| *byte == b'/')
        .any(|part| matches!(part, b"" | b"." | b".." | b".git"))
    {
        return Err("the PR base contains an invalid source path".into());
    }
    #[cfg(unix)]
    let relative = {
        use std::os::unix::ffi::OsStrExt;
        Path::new(std::ffi::OsStr::from_bytes(name))
    };
    #[cfg(not(unix))]
    let relative = Path::new(str::from_utf8(name).map_err(|e| e.to_string())?);
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("the PR base contains an invalid source path".into());
    }
    Ok(relative)
}

impl Pair {
    pub fn load(root: &Path, base: &str, candidate: &str) -> Result<Self> {
        let _inventory = crate::timing::span("inventory_commits");
        Ok(Self {
            base: Tree::load(root, base)?,
            candidate: Tree::load(root, candidate)?,
        })
    }

    pub fn materialize(&self, repository: &Path, base: &Path, candidate: &Path) -> Result<()> {
        read(repository, |reader| {
            self.base.materialize(reader, base, None)?;
            self.candidate
                .materialize(reader, candidate, Some((&self.base, base)))
        })
    }
}

pub struct Reader {
    requests: ChildStdin,
    response: BufReader<ChildStdout>,
}

pub fn read<T>(root: &Path, load: impl FnOnce(&mut Reader) -> Result<T>) -> Result<T> {
    let mut child = repository::git(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = load(&mut Reader {
        requests: child.stdin.take().expect("piped requests"),
        response: BufReader::new(child.stdout.take().expect("piped responses")),
    });
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let value = result?;
    if !status.success() {
        return Err("could not finish reading protected Git inputs".into());
    }
    Ok(value)
}

impl Reader {
    fn transfer(&mut self, object: &str, mut output: impl Write, limit: u64) -> Result<()> {
        writeln!(self.requests, "{object}").map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.response
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        let size = line
            .strip_suffix('\n')
            .and_then(|line| line.strip_prefix(object))
            .and_then(|line| line.strip_prefix(" blob "))
            .and_then(|raw| raw.parse::<u64>().ok())
            .ok_or("cannot read a source blob from Git")?;
        if size > limit {
            return Err(format!("expected a regular file within {limit} bytes"));
        }
        let copied = io::copy(&mut self.response.by_ref().take(size), &mut output)
            .map_err(|e| e.to_string())?;
        if copied != size {
            return Err("incomplete source blob from Git".into());
        }
        let mut newline = [0];
        self.response
            .read_exact(&mut newline)
            .map_err(|e| e.to_string())?;
        if newline != *b"\n" {
            return Err("invalid Git blob framing".into());
        }
        Ok(())
    }

    pub fn optional(&mut self, tree: &Tree, path: &str, limit: u64) -> Result<Option<Vec<u8>>> {
        if !safe_path(path) || path.len() > 4096 {
            return Err(format!("invalid protected path {path:?}"));
        }
        let Some(entry) = tree.entries.get(path.as_bytes()) else {
            return Ok(None);
        };
        let Entry::Blob(object) = entry else {
            return Err(format!(
                "{path} at trusted revision {} must be a regular file",
                tree.revision
            ));
        };
        let mut bytes = Vec::new();
        self.transfer(object, &mut bytes, limit)
            .map_err(|e| format!("{path}: {e}"))?;
        Ok(Some(bytes))
    }

    pub fn required(&mut self, tree: &Tree, path: &str, limit: u64) -> Result<Vec<u8>> {
        self.optional(tree, path, limit)?
            .ok_or_else(|| format!("{path} is missing from trusted revision {}", tree.revision))
    }

    pub fn copy_policy(&mut self, tree: &Tree, dir: &Path) -> Result<()> {
        const LIMIT: u64 = 4 * 1024 * 1024;
        let (config, baseline) = match self.optional(tree, policy::NESTED_CONFIG, LIMIT)? {
            Some(data) => (data, policy::NESTED_BASELINE),
            None => (
                self.optional(tree, policy::CONFIG_FILE, LIMIT)?
                    .ok_or_else(|| {
                        format!(
                            "{} or {} is missing from trusted revision {}",
                            policy::NESTED_CONFIG,
                            policy::CONFIG_FILE,
                            tree.revision
                        )
                    })?,
                policy::BASELINE_FILE,
            ),
        };
        fs::write(dir.join(policy::CONFIG_FILE), config).map_err(|e| e.to_string())?;
        if let Some(data) = self.optional(tree, baseline, 16 * 1024 * 1024)? {
            fs::write(dir.join(policy::BASELINE_FILE), data).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
