"""Count added executable lines and branch outcomes in LLVM's LCOV export.

Run from the measured checkout. All changed Rust production files must match
the selected commit. There is no allowlist of functions or uncovered paths.
"""

import argparse
import hashlib
import json
import re
import subprocess
from collections import Counter
from pathlib import Path


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", "--no-replace-objects", *args])


def lines_added(base: str, candidate: str) -> dict[str, set[int]]:
    for revision in (base, candidate):
        if not re.fullmatch(r"[a-f0-9]{40}(?:[a-f0-9]{24})?", revision):
            raise ValueError("use full lowercase commit IDs")
    flags = (
        "--no-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--diff-filter=AM",
    )
    paths = git("diff", *flags, "--name-only", "-z", base, candidate, "--", "src")
    changes: dict[str, set[int]] = {}
    for name in paths.decode().split("\0"):
        if not name.endswith(".rs"):
            continue
        if Path(name).read_bytes() != git("show", f"{candidate}:{name}"):
            raise ValueError(f"{name} does not match the measured revision")
        diff = git("diff", *flags, "-U0", base, candidate, "--", name).decode()
        added = set[int]()
        for start, count in re.findall(
            r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", diff, re.MULTILINE
        ):
            added.update(range(int(start), int(start) + int(count or "1")))
        if added:
            changes[name] = added
    if not changes:
        raise ValueError("no changed Rust inputs")
    return changes


def read_trace(
    data: bytes, root: Path
) -> dict[str, tuple[dict[int, bool], list[tuple[int, bool]]]]:
    files: dict[str, tuple[dict[int, bool], list[tuple[int, bool]]]] = {}
    current = None
    for line in data.decode().splitlines():
        if line.startswith("SF:"):
            current = Path(line[3:]).resolve().relative_to(root).as_posix()
            if current in files:
                raise ValueError(f"duplicate trace for {current}")
            files[current] = {}, []
        elif line == "end_of_record":
            current = None
        elif line.startswith("DA:"):
            if not current:
                raise ValueError("no file for executable line")
            number, count, *_ = line[3:].split(",")
            files[current][0][int(number)] = int(count) > 0
        elif line.startswith("BRDA:"):
            if not current:
                raise ValueError("no file for branch")
            number, _, _, taken = line[5:].split(",")
            files[current][1].append((int(number), taken != "-" and int(taken) > 0))
    if current:
        raise ValueError("truncated trace")
    return files


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--lcov", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    added = lines_added(args.base, args.candidate)
    data = args.lcov.read_bytes()
    trace = read_trace(data, Path.cwd().resolve())
    metrics = {}
    total = Counter[str]()
    for path, changed in sorted(added.items()):
        if path not in trace:
            raise ValueError(f"missing LCOV for {path}")
        executable, outcomes = trace[path]
        lines = sorted(changed.intersection(executable))
        branches = [(n, taken) for n, taken in outcomes if n in changed]
        counts = {
            "added": len(changed),
            "executable": len(lines),
            "covered": sum(executable[n] for n in lines),
            "branches": len(branches),
            "taken": sum(taken for _, taken in branches),
        }
        total.update(counts)
        metrics[path] = {
            **counts,
            "missed_lines": [n for n in lines if not executable[n]],
            "missed_branches": sorted(n for n, taken in branches if not taken),
        }
    output = {
        "base": args.base,
        "candidate": args.candidate,
        "lcov_sha256": hashlib.sha256(data).hexdigest(),
        "total": dict(total),
        "files": metrics,
    }
    args.output.write_text(json.dumps(output, indent=2) + "\n")
    print(output["total"])


if __name__ == "__main__":
    main()
