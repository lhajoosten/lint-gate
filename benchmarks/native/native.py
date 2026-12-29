"""Compare exact native invocations, legacy comparison and signed checks on reviewed snapshots."""

import argparse
import hashlib
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path
from typing import Any

from measure import measure, phase, usage
from scanner import sha
from workloads import PRODUCER, TREES, WORKER, prepare

type Object = dict[str, Any]


def keep(stats: Object, name: str, sample: Object) -> None:
    series = stats.setdefault(name, [])
    series.append([sample[k] for k in ("exit", "wall_ms", "cpu_ms", "max_rss_kib")])
    print(name, series[-1], flush=True)


def cli(
    stats: Object, label: str, root: Path, command: list[str], allowed: set[int]
) -> Object:
    metrics, stdout, stderr = measure(root, command)
    keep(stats, label, metrics)
    if metrics["exit"] not in allowed or stderr:
        raise RuntimeError(label, stderr[:300], stdout[:300])
    return json.loads(stdout)


def job_run(
    job: Object, stats: Object, base: Path, tree: Path, iteration: int
) -> Object:
    # Only for disposable copies of known, reviewed sources. A given target directory
    # never crosses a source revision, policy, environment or trust boundary.
    home = base / job["id"]
    home.mkdir(exist_ok=True)
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(home),
        "TMPDIR": str(home),
        "NO_COLOR": "1",
        "COLUMNS": "2048",
        "PYTHONNOUSERSITE": "1",
        "CARGO_HOME": os.environ["CARGO_HOME"],
        "CARGO_NET_OFFLINE": "true",
        "CARGO_TARGET_DIR": str(home / "target"),
        "CARGO_BUILD_JOBS": "2",
        "CARGO_PROFILE_DEV_DEBUG": "0",
        "RAYON_NUM_THREADS": "2",
    }
    started = time.monotonic_ns()
    PRODUCER["verify"](job, home, env)
    cwd = tree / job["root"]
    command = PRODUCER["invocation"](job, home, cwd)
    inventory = (
        PRODUCER["target_inventory"](cwd, env) if job["engine"] == "clippy" else None
    )
    stats.setdefault("initialization_ms", {}).setdefault(job["engine"], []).append(
        (time.monotonic_ns() - started) / 1e6
    )
    sample, stdout, stderr = measure(cwd, command, env, inherit=False)
    elapsed_ms = (time.monotonic_ns() - started) // 1_000_000
    keep(stats, job["engine"], sample)
    (base / f"{job['id']}-{iteration}.stdout").write_bytes(stdout)
    (base / f"{job['id']}-{iteration}.stderr").write_bytes(stderr)
    if stderr and not PRODUCER["expected_stderr"](command, sample["exit"], stderr):
        raise RuntimeError(job["id"], stderr[:500])
    keys = ("id", "engine", "version", "config_sha256", "scope_sha256")
    return {
        **{k: job[k] for k in keys},
        **({"cargo_inventory": inventory} if inventory is not None else {}),
        "workspace": str(cwd),
        "exit_code": sample["exit"],
        "stdout": stdout.decode(),
        "elapsed_ms": elapsed_ms,
    }


def sign(directory: Path, receipt: Object) -> None:
    envelope = directory / "receipt.json"
    envelope.write_text(json.dumps(receipt, ensure_ascii=False, separators=(",", ":")))
    # Ephemeral test key only. This is not a production attestation service.
    subprocess.run(
        [
            "openssl",
            "pkeyutl",
            "-sign",
            "-rawin",
            "-inkey",
            str(directory / "fixture.key"),
            "-in",
            str(envelope),
            "-out",
            str(directory / "receipt.sig"),
        ],
        check=True,
    )


def run(args: argparse.Namespace, project: str) -> None:
    destination = args.work / project
    runtime = sha(WORKER)
    base, candidate = prepare(
        args.snapshots / project, destination, args.extras.resolve(strict=True), runtime
    )
    repo = destination / "repo"
    command = [
        str(args.cli),
        "check",
        "--root",
        str(repo),
        "--base",
        base,
        "--candidate",
        candidate,
    ]
    stats: Object = {
        "tree": TREES[project],
        "worker": runtime,
        "before": sha(args.before),
        "after": sha(args.cli),
        "columns": ["exit", "wall_ms", "cpu_ms", "max_rss_kib"],
        "load_before": os.getloadavg(),
    }
    expected = None
    with tempfile.TemporaryDirectory(dir=destination) as tmp:
        worker = Path(tmp)
        tree = worker / "tree"
        tree.mkdir()
        PRODUCER["export"](
            repo, candidate, tree, cargo=project in {"rivet", "lint-gate"}
        )
        for i in range(1 + args.repeat):
            legacy = cli(
                stats,
                "existing",
                repo,
                [
                    str(args.before),
                    "compare",
                    "--root",
                    ".",
                    "--base-root",
                    ".",
                    "--explain",
                    "--base-revision",
                    base,
                    "--candidate-revision",
                    candidate,
                ],
                {0, 1},
            )
            pipeline = usage()
            preview = cli(stats, "preview", repo, [*command, "--plan"], {0})
            plan = preview["plan"]
            stats["jobs"] = [
                {
                    k: job[k]
                    for k in ("engine", "version", "scope_sha256", "config_sha256")
                }
                | {"files": len(job["files"])}
                for job in plan["jobs"]
            ]
            started = usage()
            runs = [job_run(job, stats, worker, tree, i) for job in plan["jobs"]]
            engines = [job["engine"] for job in plan["jobs"]]
            phase(stats, "native", started, engines)
            receipt = {
                k: plan[k] for k in ("schema", "base", "candidate", "runner_sha256")
            }
            receipt.update(plan_sha256=preview["plan_sha256"], runs=runs, tests=[])
            signing = time.monotonic_ns()
            sign(destination, receipt)
            stats.setdefault("test_signing_ms", []).append(
                (time.monotonic_ns() - signing) / 1e6
            )
            checked = cli(
                stats,
                "verify",
                repo,
                [
                    *command,
                    "--evidence",
                    str(destination / "receipt.json"),
                    "--signature",
                    str(destination / "receipt.sig"),
                ],
                {0, 1, 2},
            )
            phase(stats, "combined", pipeline, ["preview", *engines, "verify"])
            if checked["source"] != legacy:
                raise RuntimeError("legacy source result changed")
            if expected is not None and expected != checked:
                raise RuntimeError("unstable normalized result")
            expected = checked
            stats.update(
                verdict=checked["status"],
                native_rules=sorted(f["rule"] for f in checked["findings"]),
                native_issues=[
                    {
                        key: issue[key]
                        for key in ("engine", "rule", "path", "start")
                        if key in issue
                    }
                    for engine in checked["engines"]
                    for issue in engine.get("issues", [])
                ],
                files=legacy["files_scanned"],
                source_findings=len(legacy["findings"]),
                diagnostics=checked["diagnostics"],
                load_after=os.getloadavg(),
                normalized_sha256=hashlib.sha256(
                    json.dumps(checked, sort_keys=True).encode()
                ).hexdigest(),
            )
            (destination / "report.json").write_text(json.dumps(checked, indent=2))
            (destination / "samples.json").write_text(
                json.dumps(stats, indent=2) + "\n"
            )
            print(
                project,
                checked["status"],
                stats["diagnostics"],
                stats["native_rules"][:5],
                flush=True,
            )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["cli", "before", "snapshots", "work", "extras"]:
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("projects", nargs="+", choices=list(TREES))
    args = parser.parse_args()
    args.cli = args.cli.resolve(strict=True)
    args.before = args.before.resolve(strict=True)
    args.work = args.work.resolve()
    args.work.mkdir(exist_ok=True)
    for project in args.projects:
        run(args, project)


if __name__ == "__main__":
    main()
