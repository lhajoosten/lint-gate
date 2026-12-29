"""Separate executable/VM startup and native graph runs on the reviewed tiny corpus."""

import argparse
import json
import os
import tempfile
from pathlib import Path
from typing import Any

from measure import measure
from scanner import sha
from workloads import PRODUCER, WORKER

type Object = dict[str, Any]


def observe(
    cwd: Path, argv: list[str], env: dict[str, str], count: int, exit_code: int
) -> Object:
    samples = []
    first = ""
    for _ in range(count + 1):
        info, output, error = measure(cwd, argv, env, inherit=False)
        if error or info["exit"] != exit_code or not output.strip():
            raise RuntimeError(argv[0], info["exit"], error[:120])
        samples.append([info[name] for name in ("wall_ms", "cpu_ms", "max_rss_kib")])
        if not first:
            first = output.decode().splitlines()[0][:130]
    result: Object = {"samples": samples}
    if "--version" in argv:
        result.update(version=first, argv=argv)
    return result


def benchmark(root: Path, fixture: Path, count: int) -> Object:
    preview = json.loads((fixture / "plan.json").read_bytes())
    plan = preview["plan"]
    if plan["runner_sha256"] != sha(WORKER):
        raise ValueError("use a matching reviewed fixture")
    tree = root / "input"
    tree.mkdir()
    PRODUCER["export"](fixture / "repo", plan["candidate"], tree, cargo=True)
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(root),
        "TMPDIR": str(root),
        "CARGO_HOME": os.environ["CARGO_HOME"],
        "CARGO_NET_OFFLINE": "true",
        "CARGO_TARGET_DIR": str(root / "target"),
        "RAYON_NUM_THREADS": "2",
        "CARGO_BUILD_JOBS": "2",
        "PYTHONNOUSERSITE": "1",
        "NO_COLOR": "1",
        "COLUMNS": "2048",
    }
    out: Object = {
        "worker": sha(WORKER),
        "load_before": os.getloadavg(),
        "columns": ["wall_ms", "cpu_ms", "max_rss_kib"],
        "startup": {},
        "graph": {},
    }
    commands = {k: list(cmd) for k, cmd in PRODUCER["TOOLS"].items() if k != "eslint"}
    for program in ("git", "node", "python3.14", "tsrs"):
        commands[program] = [program, "--version"]
    for engine, command in sorted(commands.items()):
        out["startup"][engine] = observe(root, command, env, count, 0)
        print(engine, "startup", flush=True)
    for job in plan["jobs"]:
        engine = job["engine"]
        if engine not in {"cargo-metadata", "dependency-cruiser", "import-linter"}:
            continue
        config = root / engine
        config.mkdir()
        argv = PRODUCER["invocation"](job, config)
        result = observe(
            tree / job["root"], argv, env, count, int(engine == "import-linter")
        )
        result["argv"] = [arg.replace(str(config), "$CONFIG") for arg in argv]
        result["files"] = len(job["files"])
        result["config_sha256"] = job["config_sha256"]
        result["scope_sha256"] = job["scope_sha256"]
        out["graph"][engine] = result
        print(engine, "graph", flush=True)
    out["load_after"] = os.getloadavg()
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clean-fixture", type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = benchmark(Path(work), args.clean_fixture.resolve(), args.repeat)
    args.output.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
