"""Local-only fixture overlays for the reviewed, pinned Source trees. No checkout hooks."""

import json
import re
import runpy
import subprocess
import tomllib
from pathlib import Path
from typing import Any

from scanner import git, snapshot

type Object = dict[str, Any]
ROOT = Path(__file__).resolve().parents[2]
WORKER = ROOT / "scripts" / "collect-native.py"
PRODUCER = runpy.run_path(str(WORKER))
FIXTURE = runpy.run_path(str(ROOT / "tests" / "native" / "qualify.py"))
TREES = {
    "lint-gate": "e0e17e180a8ed860f2d0a15293c363d5c8d40740",
    "rivet": "3c5858901fcbea73012bdc3b2e9fce16537aa7c1",
    "python-sample": "f831e00cc0b1245c3f6f1bfec6c02cc93e3e5c3b",
    "product-tree": "8575e620dbd058150c2ea9da1d57d610cf1acabb",
}


def declarative_oxlint(config: Path) -> Object:
    """Preserve the audited literal non-type-aware subset. Never evaluate project code."""
    source = config.read_text()
    plugins = re.search(r"plugins: (\[.*\]),", source)
    assert plugins
    names = re.findall(r'^\s+"([^"]+)": "(error|off|warn)",', source, re.MULTILINE)
    typed = (
        "typescript/no-unsafe-",
        "typescript/no-misused-promises",
        "typescript/no-unnecessary-condition",
    )
    rules = {
        key: value for key, value in names if not key.startswith((*typed, "design/"))
    }
    return {
        "plugins": json.loads(plugins.group(1)),
        "categories": {"correctness": "error", "suspicious": "warn"},
        "rules": rules,
    }


def toml_section(project: Path, name: str) -> str:
    """Only for the two pinned fixtures. Round-trip check the extracted native tables."""
    raw = project.read_text()
    marker = "[tool." + name
    start = raw.index(marker)
    lines = []
    for line in raw[start:].splitlines():
        if line.startswith("[") and not line.startswith(marker):
            break
        if line.startswith(marker):
            line = line.replace(marker + ".", "[", 1) if line != marker + "]" else ""
        lines.append(line)
    native = "\n".join(lines) + "\n"
    if tomllib.loads(native) != tomllib.loads(raw)["tool"][name]:
        raise ValueError(f"{name} configuration drift")
    return native


def job(
    engine: str,
    root: str,
    paths: list[str],
    rules: list[str],
    config: str | None = None,
) -> Object:
    result = FIXTURE["job"](engine, root, rules, config)
    result["paths"] = paths
    result["type_aware"] = False
    return result


def python_jobs(name: str, repo: Path, extras: Path) -> list[Object]:
    root, paths = (
        ("backend", ["app", "tests"]) if name == "product-tree" else (".", ["src"])
    )
    project = repo / root / "pyproject.toml"
    ty = toml_section(project, "ty")
    if "[environment]" not in ty:
        ty += '\n[environment]\npython-version = "3.14"\n'
    ty = ty.replace(
        "[environment]", f"[environment]\nextra-paths = [{json.dumps(str(extras))}]"
    )
    (repo / ".lint-gate/ty.toml").write_text(ty)
    result = [
        job(
            "ruff",
            root,
            paths,
            ["F401", "F821", "I001"],
            project.relative_to(repo).as_posix(),
        ),
        job(
            "ty",
            root,
            paths,
            ["invalid-assignment", "unresolved-reference"],
            ".lint-gate/ty.toml",
        ),
    ]
    if name == "python-sample":
        native = tomllib.loads(project.read_text())["tool"]["importlinter"]
        result.append(
            job(
                "import-linter",
                "src",
                [native["root_package"]],
                [contract["name"] for contract in native["contracts"]],
                "pyproject.toml",
            )
        )
    if name == "product-tree":
        oxlint = declarative_oxlint(repo / "frontend/oxlint.config.ts")
        (repo / ".lint-gate/oxlint.json").write_text(json.dumps(oxlint, sort_keys=True))
        result.append(
            job(
                "oxlint",
                "frontend",
                ["src", "vite.config.ts"],
                ["eslint(no-unused-vars)", "typescript(no-explicit-any)"],
                ".lint-gate/oxlint.json",
            )
        )
    return result


def rust_job() -> Object:
    return job(
        "clippy",
        ".",
        ["."],
        [
            "clippy::needless_bool",
            "clippy::chunks_exact_to_as_chunks",
            "clippy::collapsible_if",
            "clippy::byte_char_slices",
        ],
    )


def exact_export(original: Path, directory: Path) -> Path:
    name = original.name
    if snapshot(original)["tree"] != TREES[name]:
        raise ValueError("unreviewed dataset")
    directory.mkdir()
    repo = directory / "repo"
    repo.mkdir()
    PRODUCER["export"](original, git(original, "rev-parse", "HEAD"), repo)
    FIXTURE["git"](repo, "init", "-q")
    FIXTURE["git"](repo, "add", "-f", "-A")
    for entry in git(original, "ls-tree", "-r", "HEAD").splitlines():
        if entry.startswith("100755 blob "):
            (repo / entry.split("\t", 1)[1]).chmod(0o755)
            FIXTURE["git"](
                repo, "update-index", "--chmod=+x", "--", entry.split("\t", 1)[1]
            )
    if git(repo, "write-tree") != TREES[name]:
        raise ValueError("export changed source bytes")
    return repo


def prepare(
    original: Path, directory: Path, extras: Path, runtime: str
) -> tuple[str, str]:
    name = original.name
    repo = exact_export(original, directory)
    key = directory / "fixture.key"
    subprocess.run(
        ["openssl", "genpkey", "-algorithm", "Ed25519", "-out", str(key)], check=True
    )
    public = subprocess.check_output(
        ["openssl", "pkey", "-in", str(key), "-pubout", "-outform", "DER"]
    )[-32:].hex()
    jobs = (
        [rust_job()]
        if name in {"lint-gate", "rivet"}
        else python_jobs(name, repo, extras)
    )
    for spec in jobs:
        path = spec["config"]
        if path:
            FIXTURE["git"](repo, "add", "-f", path)
    FIXTURE["write"](
        repo,
        ".lint-gate/check.json",
        {"schema": 1, "runner_sha256": runtime, "public_key": public, "engines": jobs},
    )
    FIXTURE["git"](repo, "add", "-f", ".lint-gate/check.json")
    base = FIXTURE["commit"](repo, "reviewed local benchmark overlay")
    if git(
        repo, "diff-tree", "--no-commit-id", "-r", "--name-only", TREES[name], base
    ).splitlines() != sorted(
        [".lint-gate/check.json"]
        + [
            j["config"]
            for j in jobs
            if j["config"] and j["config"].startswith(".lint-gate/")
        ]
    ):
        raise ValueError("unintended benchmark overlay")
    # Keep every selected input byte-identical while still testing a distinct revision.
    candidate = FIXTURE["commit"](repo, "same inputs, new revision")
    return base, candidate
