"""Interleave frozen before/after CLIs on pinned clean Git trees. Linux, no installs."""

import argparse
import hashlib
import json
import os
import platform
import subprocess
import tempfile
from pathlib import Path
from typing import Any

from measure import measure

type Object = dict[str, Any]
PROJECTS = ("lint-gate", "rivet", "python-sample", "product-tree")
CASES = {
    "startup": ["--version"],
    "scan": ["scan", "--root", "."],
    "compare": ["compare", "--root", ".", "--base-root", ".", "--explain"],
}


def git(root: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "--no-optional-locks", "-C", str(root), *args], text=True
    ).strip()


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot(root: Path) -> Object:
    if git(root, "status", "--porcelain", "--untracked-files=all"):
        raise ValueError(f"{root} is not clean")
    return {
        "tree": git(root, "rev-parse", "HEAD^{tree}"),
        "policy_sha256": sha(root / ".lint-gate" / "policy.json"),
    }


def pairs(
    binaries: dict[str, Path], root: Path, args: list[str], repeats: int
) -> Object:
    case = "startup" if args == ["--version"] else args[0]
    expected = None
    samples: Object = {"command": ["lint-gate", *args], "before": [], "after": []}
    with tempfile.TemporaryDirectory() as temp:
        for index in range(repeats + 2):
            profiling = index == repeats + 1
            if profiling and case == "startup":
                break
            for name in list(binaries) if index % 2 == 0 else list(reversed(binaries)):
                binary = binaries[name]
                env = (
                    {"LINT_GATE_TIMING_FILE": f"{temp}/{name}.json"}
                    if profiling
                    else None
                )
                run, stdout, stderr = measure(root, [str(binary), *args], env)
                if run["exit"] not in (0, 1) or stderr:
                    raise RuntimeError((root, args, run, stderr, stdout[:300]))
                if case != "startup":
                    if expected is None:
                        report = json.loads(stdout)
                        samples.update(
                            files=report["files_scanned"],
                            findings=len(report["findings"]),
                            stdout_sha256=run["stdout_sha256"],
                            exit=run["exit"],
                        )
                        if case == "source-scan":
                            samples["observed"] = [
                                [f["path"], f["rule"], f["status"]]
                                for f in report["findings"]
                            ]
                            samples["categories"] = [
                                change["category"]
                                for change in report["comparison"]["changes"]
                            ]
                        expected = (stdout, run["exit"])
                    if expected != (stdout, run["exit"]):
                        raise RuntimeError(f"verdict or report drift for {root} {case}")
                if profiling:
                    samples[name + "_profile"] = run["timing"]
                else:
                    samples[name].append(
                        [run[k] for k in ("wall_ms", "cpu_ms", "max_rss_kib")]
                    )
    return samples


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, required=True)
    parser.add_argument("--snapshots", type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--project", action="append", choices=PROJECTS)
    args = parser.parse_args()
    binaries = {"before": args.before.resolve(), "after": args.after.resolve()}
    data: Object = {
        "host": platform.platform(),
        "cpu_count": os.cpu_count(),
        "load_before": os.getloadavg(),
        "sha256": {name: sha(path) for name, path in binaries.items()},
        "samples": ["wall_ms", "cpu_ms", "max_rss_kib"],
        "warm_repeats": args.repeat,
    }
    for project in args.project or PROJECTS:
        root = args.snapshots.resolve() / project
        runs = snapshot(root)
        for case, command in CASES.items():
            runs[case] = pairs(binaries, root, command, args.repeat)
            print(project, case, flush=True)
        if snapshot(root)["tree"] != runs["tree"]:
            raise ValueError("input changed during measurement")
        data[project] = runs
        data["load_after"] = os.getloadavg()
        args.output.write_text(json.dumps(data, indent=2) + "\n")
    for name, binary in binaries.items():
        if data["sha256"][name] != sha(binary):
            raise ValueError("compiler artifact changed during measurement")


if __name__ == "__main__":
    main()
