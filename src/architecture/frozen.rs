//! Only the protected source-scan entry point can attach a reviewed dependency tree.
//! No package manager or candidate script runs here.
use crate::check::digest;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Error};
use std::path::Path;

pub(super) fn attach(root: &Path) -> io::Result<bool> {
    let store = std::env::var_os("LINT_GATE_NODE_STORE");
    let pins = std::env::var_os("LINT_GATE_NODE_PINS");
    let (store, pins) = match (store, pins) {
        (None, None) => return Ok(false),
        (Some(s), Some(p)) if Path::new(&s).is_absolute() => (s, p),
        _ => {
            return Err(Error::other(
                "need absolute resolver store and protected pins",
            ));
        }
    };
    if !cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        return Err(Error::other("unsupported frozen resolver platform"));
    }
    let pins: BTreeMap<String, String> = serde_json::from_slice(pins.as_encoded_bytes())?;
    let key = input_key(root)?;
    stage(
        &Path::new(&store).join(&key),
        root,
        pins.get(&key)
            .ok_or_else(|| Error::other("unapproved dependency inputs"))?,
    )?;
    Ok(true)
}
fn input_key(root: &Path) -> io::Result<String> {
    let mut input = String::new();
    for name in ["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"] {
        input.push_str(&hash_file(&root.join(name))?);
    }
    Ok(digest(input.as_bytes()))
}
fn stage(source: &Path, root: &Path, expected: &str) -> io::Result<()> {
    let target = root.join("node_modules");
    if fs::symlink_metadata(source)?.file_type().is_symlink() {
        return Err(Error::other("invalid snapshot root"));
    }
    reject_shadowing(root)?;
    fs::create_dir(&target)?;
    let actual = copy_snapshot(source, &target)?;
    if expected != actual {
        return Err(Error::other("resolver snapshot digest mismatch"));
    }
    Ok(())
}

fn hash_file(path: &Path) -> io::Result<String> {
    let bytes = crate::policy::bounded_read(path, 64 * 1024 * 1024)?
        .ok_or_else(|| Error::other("oversized resolver file"))?;
    Ok(digest(&bytes))
}

fn reject_shadowing(root: &Path) -> io::Result<()> {
    for item in walkdir::WalkDir::new(root) {
        if item?.file_name() == "node_modules" {
            return Err(Error::other(
                "committed node_modules cannot shadow resolver",
            ));
        }
    }
    Ok(())
}

fn copy_snapshot(source: &Path, target: &Path) -> io::Result<String> {
    let mut entries = BTreeMap::new();
    let mut links = Vec::new();
    for item in walkdir::WalkDir::new(source).min_depth(1) {
        let item = item?;
        let path = item.path().strip_prefix(source).map_err(Error::other)?;
        let name = path
            .to_str()
            .ok_or_else(|| Error::other("non-UTF8 resolver path"))?;
        let dst = target.join(path);
        let kind = item.file_type();
        if kind.is_dir() {
            fs::create_dir(dst)?;
            continue;
        }
        if name.chars().any(char::is_control) {
            return Err(Error::other("invalid snapshot path"));
        }
        let record = copy_entry(&item, dst, &mut links)?;
        entries.insert(name.to_owned(), record);
    }
    restore_links(target, links)?;
    let mut manifest = String::new();
    for (path, record) in entries {
        manifest.push_str(&format!("{record} {path}\n"));
    }
    Ok(digest(manifest.as_bytes()))
}

type Link = (std::path::PathBuf, std::path::PathBuf);
fn copy_entry(
    item: &walkdir::DirEntry,
    dst: std::path::PathBuf,
    links: &mut Vec<Link>,
) -> io::Result<String> {
    let kind = item.file_type();
    let record = if kind.is_file() {
        fs::copy(item.path(), &dst)?;
        format!("F{}", hash_file(&dst)?)
    } else if kind.is_symlink() {
        let link = fs::read_link(item.path())?;
        if link.is_absolute() {
            return Err(Error::other("absolute package link"));
        }
        let record = format!("L{}", digest(link.as_os_str().as_encoded_bytes()));
        links.push((link, dst));
        record
    } else {
        return Err(Error::other("unexpected resolver entry"));
    };
    Ok(record)
}
fn restore_links(target: &Path, links: Vec<Link>) -> io::Result<()> {
    for (link, dst) in &links {
        link_package(link, dst)?;
    }
    let anchor = target.canonicalize()?;
    for (_, dst) in links {
        if !dst.canonicalize()?.starts_with(&anchor) {
            return Err(Error::other("external package link"));
        }
    }
    Ok(())
}
#[cfg(unix)]
fn link_package(link: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(link, dst)
}
#[cfg(not(unix))]
fn link_package(_: &Path, _: &Path) -> io::Result<()> {
    Err(Error::other("unsupported resolver platform"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn verified_copy_rejects_mutation_and_shadowing() {
        let store = tempfile::tempdir().unwrap();
        let path = store.path().join("lib.js");
        fs::write(&path, b"one").unwrap();
        let pin = digest(format!("F{} lib.js\n", digest(b"one")).as_bytes());
        let root = tempfile::tempdir().unwrap();
        stage(store.path(), root.path(), &pin).unwrap();
        assert!(stage(store.path(), root.path(), &pin).is_err());
        fs::write(path, b"two").unwrap();
        assert_eq!(
            fs::read(root.path().join("node_modules/lib.js")).unwrap(),
            b"one"
        );
        let clean = tempfile::tempdir().unwrap();
        assert!(stage(store.path(), clean.path(), &pin).is_err());
    }
    #[test]
    fn package_links_cannot_escape_the_snapshot() {
        for link in ["../outside", "/tmp", "missing"] {
            let input = tempfile::tempdir().unwrap();
            let output = tempfile::tempdir().unwrap();
            fs::write(output.path().join("outside"), b"external").unwrap();
            fs::create_dir(output.path().join("modules")).unwrap();
            link_package(Path::new(link), &input.path().join("lib")).unwrap();
            assert!(copy_snapshot(input.path(), &output.path().join("modules")).is_err());
        }
    }
}
