"""Reproduce the difference between native totals and actual internal modules.

Run only on the pinned independent Product Tree snapshot. Never load the
application's custom Python contract. Do not treat this probe as a gate pass.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from collections import Counter
from importlib.metadata import version
from pathlib import Path
from typing import Any

import grimp
from scanner import sha
from workloads import FIXTURE, PRODUCER, TREES, exact_export, job


def builtin_config(original: Path, target: Path) -> Counter[str]:
    parts = original.read_text().split("[[tool.importlinter.contracts]]")
    header, plugin, *rules = parts
    if 'type = "capabilities"' not in plugin:
        raise ValueError("review the changed custom contract")
    target.write_text(
        header.split("contract_types =")[0]
        + "\n"
        + "".join("[[tool.importlinter.contracts]]" + item for item in rules)
    )
    native = tomllib.loads(target.read_text())["tool"]["importlinter"]
    counts = Counter(str(contract["type"]) for contract in native["contracts"])
    if (
        set(native) != {"root_package", "include_external_packages", "contracts"}
        or native["root_package"] != "app"
        or not native["include_external_packages"]
        or counts != {"protected": 6, "forbidden": 7}
    ):
        raise ValueError("unapproved built-in contracts")
    return counts


def native_header(directory: Path, config: Path) -> tuple[int, int]:
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(directory.parent),
        "NO_COLOR": "1",
        "COLUMNS": "2048",
        "PYTHONNOUSERSITE": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
    }
    PRODUCER["verify"](
        {"engine": "import-linter", "version": "2.18", "type_aware": False},
        directory,
        env,
    )
    code, text = PRODUCER["invoke"](
        ["lint-imports", "--no-logo", "--no-cache", str(config)], directory, env, 60
    )
    header = re.search(
        r"^Analyzed (\d+) files, (\d+) dependencies\.$", text, re.MULTILINE
    )
    if (
        code != 0
        or not header
        or not text.strip().endswith("Contracts: 13 kept, 0 broken.")
    ):
        raise ValueError("unexpected built-in verdict")
    return int(header[1]), int(header[2])


def graph_inventory(repo: Path, temporary: Path) -> dict[str, Any]:
    original = repo / "backend/importlinter.toml"
    selected = temporary / "builtin.toml"
    counts = builtin_config(original, selected)
    work = temporary / "graph"
    shutil.copytree(repo / "backend/app", work / "app")
    files = {
        p.relative_to(work)
        .with_suffix("")
        .as_posix()
        .replace("/", ".")
        .removesuffix(".__init__")
        for p in (work / "app").rglob("*.py")
    }
    observed, dependencies = native_header(work, selected)
    # This separate benchmark asks Grimp specifically for *internal* modules.
    # No extra graph traversal runs in the gate.
    sys.path.append(str(work))
    try:
        modules = grimp.build_graph(
            "app", include_external_packages=False, cache_dir=None
        ).modules
    finally:
        sys.path.pop()
    missing = files - modules
    if (
        len(files) != 208
        or len(missing) != 48
        or not modules <= files
        or not all(path.startswith("app.migrations.versions.") for path in missing)
    ):
        raise ValueError("internal coverage changed")
    return {
        "source_config_sha256": sha(original),
        "builtin_config_sha256": sha(selected),
        "builtins_kept": counts,
        "custom_contracts_omitted": 1,
        "analyzed_including_external": observed,
        "dependencies": dependencies,
        "python_files": len(files),
        "internal_modules": len(modules),
        "omitted_migrations": len(missing),
    }


def preview(cli: Path, repo: Path, temporary: Path) -> dict[str, int]:
    public, runtime = FIXTURE["signing_fixture"](temporary / "test-key")
    native = job("import-linter", "backend", ["app"], [], "backend/importlinter.toml")
    types = job("ty", "backend", ["app"], ["invalid-assignment"], ".lint-gate/ty.toml")
    FIXTURE["write"](
        repo, ".lint-gate/ty.toml", '[environment]\npython-version="3.14"\n'
    )
    FIXTURE["write"](
        repo,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [native, types],
        },
    )
    outcomes = {}
    for case, reason in [
        ("original", "contract_types"),
        ("builtins", "invalid Python module name"),
    ]:
        if case == "builtins":
            shutil.copyfile(
                temporary / "builtin.toml", repo / "backend/importlinter.toml"
            )
        head = FIXTURE["commit"](repo, "local probe of " + case)
        out = subprocess.run(
            [
                cli,
                "check",
                "--root",
                repo,
                "--base",
                head,
                "--candidate",
                head,
                "--plan",
            ],
            capture_output=True,
            check=False,
        )
        report = json.loads(out.stdout)
        if (
            out.returncode != 2
            or report["status"] != "incomplete"
            or reason not in str(report["diagnostics"])
        ):
            raise ValueError(case, out.returncode, report["diagnostics"])
        outcomes[case] = out.returncode
    return outcomes


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["cli", "snapshots", "output"]:
        parser.add_argument("--" + key, required=True, type=Path)
    args = parser.parse_args()
    tools = {engine: version(engine) for engine in ("grimp", "import-linter")}
    if tools != {"grimp": "3.21", "import-linter": "2.18"}:
        raise ValueError("use the pinned tools")
    with tempfile.TemporaryDirectory() as work:
        temporary = Path(work)
        repo = exact_export(args.snapshots / "product-tree", temporary / "dataset")
        data = {
            "tree": TREES["product-tree"],
            "after": sha(args.cli),
            "versions": tools,
            **graph_inventory(repo, temporary),
            "preview_exit": preview(args.cli, repo, temporary),
        }
    args.output.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
