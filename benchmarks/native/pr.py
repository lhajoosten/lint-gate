"""Measure Source's actual merge-candidate CLI on a one-file change per reviewed tree."""

import argparse
import json
import os
import tempfile
from pathlib import Path
from typing import Any

from scanner import git, pairs, sha
from workloads import FIXTURE, TREES, exact_export

PATHS = {
    "lint-gate": "src/analyzer.rs",
    "rivet": "src/changed.rs",
    "python-sample": None,
    "product-tree": "frontend/src/core/components/Feedback.tsx",
}


def addition(suffix: str) -> str:
    """One new function, complexity 13. Only the source-only CLI reads this fixture."""
    if suffix == ".rs":
        lines = ["pub fn benchmark_only(x: u32) -> u32 {"]
        lines.extend(f"    if x == {i} {{ return {i + 1}; }}" for i in range(12))
        lines.extend(["    x", "}"])
    elif suffix == ".py":
        lines = ["def benchmark_only(x: int) -> int:"]
        lines.extend(f"    if x == {i}:\n        return {i + 1}" for i in range(12))
        lines.append("    return x")
    elif suffix == ".tsx":
        lines = ["export function benchmarkOnly(x: number): number {"]
        lines.extend(f"    if (x === {i}) return {i + 1};" for i in range(12))
        lines.extend(["    return x;", "}"])
    else:
        raise ValueError(suffix)
    return "\n\n" + "\n".join(lines) + "\n"


def benchmark(
    original: Path, binaries: dict[str, Path], repeats: int
) -> dict[str, Any]:
    project = original.name
    with tempfile.TemporaryDirectory() as work:
        repo = exact_export(original, Path(work) / "isolated")
        base = FIXTURE["commit"](repo, "pinned tree")
        path = PATHS[project]
        if path is None:
            digest = "1fd19841fc90196314efd1bbfeacc2dcb531e24da4497046d0b8ae32270a4154"
            (source,) = (p for p in (repo / "src").rglob("*.py") if sha(p) == digest)
            path = source.relative_to(repo).as_posix()
        target = repo / path
        original_sha = sha(target)
        with target.open("ab") as file:
            file.write(addition(target.suffix).encode())
        FIXTURE["git"](repo, "add", "-f", path)
        head = FIXTURE["commit"](repo, "one function over the limit")
        if git(repo, "diff", "--name-only", base, head) != path:
            raise ValueError("unexpected source changes")
        command = ["source-scan", "--root", ".", "--base", base, "--head", head]
        samples = pairs(binaries, repo, command, repeats)
        if (
            samples["exit"] != 1
            or samples["observed"] != [[path, "cyclomatic-complexity", "blocking"]]
            or samples["categories"] != ["new"]
        ):
            raise ValueError(f"{project}: seed did not reproduce")
        return {
            "tree": TREES[project],
            "candidate_tree": git(repo, "rev-parse", "HEAD^{tree}"),
            "path": path,
            "original_sha256": original_sha,
            "changed_sha256": sha(target),
            "samples": samples,
        }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["before", "after", "snapshots", "output"]:
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--project", action="append", choices=PATHS)
    args = parser.parse_args()
    binaries = {
        "before": args.before.resolve(strict=True),
        "after": args.after.resolve(strict=True),
    }
    data: dict[str, Any] = {
        "load_before": os.getloadavg(),
        "sha256": {key: sha(binary) for key, binary in binaries.items()},
        "columns": ["wall_ms", "cpu_ms", "max_rss_kib"],
    }
    for project in args.project or PATHS:
        data[project] = benchmark(
            args.snapshots.resolve() / project, binaries, args.repeat
        )
        print(project, data[project]["samples"]["observed"], flush=True)
        data["load_after"] = os.getloadavg()
        args.output.write_text(json.dumps(data, indent=2) + "\n")
    for name, binary in binaries.items():
        if sha(binary) != data["sha256"][name]:
            raise ValueError("binary changed during measurement")


if __name__ == "__main__":
    main()
