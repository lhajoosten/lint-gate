"""Verify the type-aware coverage gap on an isolated Product Tree copy without installed frontend packages."""

import argparse
import json
import tempfile
from pathlib import Path
from typing import Any

from scanner import sha
from workloads import FIXTURE, TREES, declarative_oxlint, exact_export, job


def probe(cli: Path, original: Path, directory: Path) -> dict[str, Any]:
    public, runtime = FIXTURE["signing_fixture"](directory)
    repo = exact_export(original, directory / "copy")
    write = FIXTURE["write"]
    config = ".lint-gate/oxlint.json"
    write(repo, config, declarative_oxlint(repo / "frontend/oxlint.config.ts"))
    scope = job(
        "oxlint",
        "frontend",
        ["src", "vite.config.ts"],
        ["eslint(no-unused-vars)", "typescript(no-explicit-any)"],
        config,
    )
    scope["type_aware"] = True
    write(
        repo,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [scope],
        },
    )
    FIXTURE["git"](repo, "add", "-f", config, ".lint-gate/check.json")
    base = FIXTURE["commit"](repo, "isolated built-in type-aware policy")
    candidate = FIXTURE["commit"](repo, "same inputs, distinct commit")
    checked = FIXTURE["check"](
        cli, repo, base, candidate, directory, runtime, incomplete=True, one=True
    )
    [engine] = checked["engines"]
    [record] = json.loads((directory / "evidence.json").read_bytes())["runs"]
    [planned] = checked["plan"]["jobs"]
    selected = set(planned["files"])
    covered: set[str] = set()
    projects = []
    for project in record["typescript"]["projects"]:
        settings = json.loads(project["candidate"])
        if settings != json.loads(project["base"]):
            raise ValueError("unexpected TypeScript policy change")
        paths = {name.removeprefix("./") for name in settings.get("files", [])}
        covered.update(paths)
        projects.append(
            {
                "name": project["config"],
                "roots": len(paths),
                "selected": len(selected & paths),
            }
        )
    if selected - covered or len(selected) != 288:
        raise ValueError("unexpected project coverage")
    gaps = {
        "frontend/tsconfig.app.json": "vite/client",
        "frontend/tsconfig.node.json": "node",
    }
    issues = engine["issues"]
    if {i["path"] for i in issues} != set(gaps) or len(issues) != len(gaps):
        raise ValueError("unexpected set of project issues")
    for item in issues:
        if (
            item["rule"] != "typescript(tsconfig-error)"
            or "start" in item
            or f"'{gaps[item['path']]}'" not in item["message"]
        ):
            raise ValueError("missing native project provenance")
    if record["exit_code"] != 1 or checked["findings"]:
        raise ValueError("unexpected findings or tool exit")
    return {
        "tree": TREES["product-tree"],
        "worker": runtime,
        "after": sha(cli),
        "version": record["version"],
        "tsrs_version": engine["tsrs_version"],
        "scope_sha256": record["scope_sha256"],
        "config_sha256": record["config_sha256"],
        "projects": projects,
        "files": len(selected),
        "uncovered": len(selected - covered),
        "type_libraries_missing": gaps,
        "rule": "typescript(tsconfig-error)",
        "tool_exit": record["exit_code"],
        "gate_exit": 2,
        "status": checked["status"],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["cli", "snapshots", "output"]:
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = probe(
            args.cli.resolve(strict=True),
            args.snapshots.resolve(strict=True) / "product-tree",
            Path(work) / "probe",
        )
        args.output.write_text(json.dumps(result, indent=2) + "\n")
