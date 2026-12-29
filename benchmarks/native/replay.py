"""Alternate two verifier builds on the exact same protected test receipts."""

import argparse
import json
import os
import tempfile
from pathlib import Path
from typing import Any

from measure import measure
from scanner import sha

type Object = dict[str, Any]


def pair(before: Path, after: Path, fixture: Path, count: int, preview: bool) -> Object:
    data = json.loads((fixture / "evidence.json").read_bytes())
    common = [
        "check",
        "--root",
        "repo",
        "--base",
        data["base"],
        "--candidate",
        data["candidate"],
    ]
    command = common + (
        ["--plan"]
        if preview
        else ["--signature", "signature", "--evidence", "evidence.json"]
    )
    stats: Object = {"before": [], "after": []}
    builds = [("before", before), ("after", after)]
    expected = None
    with tempfile.TemporaryDirectory() as work:
        for i in range(count + 2):
            timing = i == count + 1
            env = (
                {"LINT_GATE_TIMING_FILE": str(Path(work) / "timing")} if timing else {}
            )
            for name, binary in builds:
                sample, stdout, stderr = measure(fixture, [str(binary), *command], env)
                if stderr or sample["exit"] != (0 if preview else 1):
                    raise RuntimeError(name, sample["exit"], stderr[:190], stdout[:250])
                if expected is not None and stdout != expected:
                    raise RuntimeError("paired verifier bytes differ")
                expected = stdout
                stats["stdout_sha256"] = sample["stdout_sha256"]
                if timing:
                    stats[name + "_timing"] = sample["timing"]
                else:
                    stats[name].append(
                        [sample[key] for key in ("wall_ms", "cpu_ms", "max_rss_kib")]
                    )
            builds.reverse()
    return stats


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["before", "after", "fixtures", "output"]:
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=5)
    args = parser.parse_args()
    before, after = args.before.resolve(strict=True), args.after.resolve(strict=True)
    data: Object = {
        "before": sha(before),
        "after": sha(after),
        "load_before": os.getloadavg(),
        "columns": ["wall_ms", "cpu_ms", "max_rss_kib"],
    }
    for name in ("native-python", "clean", "modular"):
        root = args.fixtures / name
        data[name] = {"receipt_sha256": sha(root / "evidence.json")}
        for label in ("plan", "check"):
            data[name][label] = pair(before, after, root, args.repeat, label == "plan")
            print(name, label, "byte-identical", flush=True)
        data["load_after"] = os.getloadavg()
        args.output.write_text(json.dumps(data, indent=2) + "\n")


if __name__ == "__main__":
    main()
