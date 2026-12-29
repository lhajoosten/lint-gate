"""Time one Linux command with the adjacent wait4 helper, including descendants' CPU."""

import hashlib
import json
import os
import resource
import subprocess
import tempfile
import time
from pathlib import Path
from typing import Any


def measure(
    cwd: Path,
    argv: list[str],
    env: dict[str, str] | None = None,
    *,
    inherit: bool = True,
) -> tuple[dict[str, Any], bytes, bytes]:
    environment = os.environ.copy() if inherit else {}
    helper = Path(os.environ["LG_WAIT4"]).resolve(strict=True)
    environment.pop("LINT_GATE_TIMING_FILE", None)
    environment.update(env or {})
    with (
        tempfile.TemporaryFile() as output,
        tempfile.TemporaryFile() as error,
        tempfile.TemporaryFile() as stats,
    ):
        subprocess.run(
            [str(helper), str(stats.fileno()), *argv],
            cwd=cwd,
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=error,
            pass_fds=(stats.fileno(),),
            check=True,
        )
        stats.seek(0)
        code, wall_ns, cpu_us, rss = map(int, stats.read().split())
        output.seek(0)
        error.seek(0)
        stdout, stderr = output.read(), error.read()
    data: dict[str, Any] = {
        "command": argv,
        "exit": code,
        "wall_ms": wall_ns / 1e6,
        "cpu_ms": cpu_us / 1000,
        "max_rss_kib": rss,
        "stdout_sha256": hashlib.sha256(stdout).hexdigest(),
    }
    if env and "LINT_GATE_TIMING_FILE" in env:
        timing = Path(env["LINT_GATE_TIMING_FILE"])
        data["timing"] = json.loads(timing.read_bytes())
    return data, stdout, stderr


def usage() -> tuple[int, float]:
    """Include the coordinator and all waited-for descendants in a serial phase."""
    process = resource.getrusage(resource.RUSAGE_SELF)
    children = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.monotonic_ns(), 1000 * sum(
        item.ru_utime + item.ru_stime for item in (process, children)
    )


def phase(
    stats: dict[str, Any], name: str, started: tuple[int, float], commands: list[str]
) -> None:
    end_ns, cpu_ms = usage()
    stats.setdefault(name + "_wall_ms", []).append((end_ns - started[0]) / 1e6)
    stats.setdefault(name + "_cpu_ms", []).append(cpu_ms - started[1])
    # Never attribute the high-water mark of an earlier sample to this sample.
    # This is the largest measured command RSS, not concurrent resident memory.
    stats.setdefault(name + "_peak_command_kib", []).append(
        max(stats[key][-1][3] for key in commands)
    )
