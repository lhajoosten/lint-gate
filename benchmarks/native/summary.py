"""Create Markdown tables directly from the checked-in, source-free local samples."""

import argparse
import json
import statistics
from collections import Counter
from pathlib import Path
from typing import Any

from scanner import PROJECTS
from workloads import TREES

type Record = dict[str, Any]
type Samples = list[list[float]]
HERE = Path(__file__).resolve().parent
HEADERS = (
    "First wall",
    "Warm wall",
    "Warm range",
    "First CPU",
    "Warm CPU",
    "First MiB",
    "Warm MiB",
)


def dataset(name: str) -> Record:
    return json.loads((HERE / "results" / f"{name}.json").read_bytes())


def table(columns: tuple[str, ...], rows: list[list[str]]) -> str:
    if any(len(row) != len(columns) for row in rows):
        raise ValueError(f"columns differ in {columns}")
    lines = [list(columns), ["---"] * len(columns), *rows]
    return "\n".join("| " + " | ".join(row) + " |" for row in lines)


def stats(samples: Samples) -> list[str]:
    if len(samples) < 3 or any(len(row) != 3 or min(row) < 0 for row in samples):
        raise ValueError("incomplete or negative sample")
    wall, cpu, rss = zip(*samples[1:], strict=True)
    return [
        f"{samples[0][0]:.1f}",
        f"{statistics.median(wall):.1f}",
        f"{min(wall):.1f}–{max(wall):.1f}",
        f"{samples[0][1]:.1f}",
        f"{statistics.median(cpu):.1f}",
        f"{samples[0][2] / 1024:.1f}",
        f"{statistics.median(rss) / 1024:.1f}",
    ]


def group(data: Record, phase: str) -> Samples:
    if phase in data:
        return [row[1:] for row in data[phase]]
    return [
        list(row)
        for row in zip(
            data[phase + "_wall_ms"],
            data[phase + "_cpu_ms"],
            data[phase + "_peak_command_kib"],
            strict=True,
        )
    ]


def source(data: Record, phase: str) -> str:
    rows = []
    for project in PROJECTS:
        case = data[project][phase]
        if data[project]["tree"] != TREES[project]:
            raise ValueError("dataset changed")
        if phase != "startup":
            expected = int(phase == "samples")
            if case["exit"] != expected or case["findings"] != expected:
                raise ValueError("source verdict changed")
        for build in ("before", "after"):
            rows.append([project, build, *stats(case[build])])
    return table(("Project", "Binary", *HEADERS), rows)


def replay(data: Record) -> str:
    rows = []
    for case in ("native-python", "clean", "modular"):
        for stage in ("plan", "check"):
            for binary in ("before", "after"):
                rows.append([case, stage, binary, *stats(data[case][stage][binary])])
    return table(("Fixture", "Command", "Build", *HEADERS), rows)


def outcomes(data: Record) -> str:
    rows = []
    for project in PROJECTS:
        case = data[project]
        source_exits = {row[0] for row in case["existing"]}
        combined = {row[0] for row in case["verify"]}
        code = ("passed", "blocking", "incomplete").index(case["verdict"])
        if combined != {code} or len(source_exits) != 1:
            raise ValueError(f"inconsistent project verdict for {project}")
        native = Counter(case["native_rules"])
        gaps = Counter(issue["rule"] for issue in case["native_issues"])
        rows.append(
            [
                project,
                str(case["files"]),
                str(case["source_findings"]),
                str(source_exits.pop()),
                f"{code} ({case['verdict']})",
                ", ".join(f"{count} × {name}" for name, count in sorted(native.items()))
                or "—",
                ", ".join(f"{count} × {name}" for name, count in sorted(gaps.items()))
                or "—",
            ]
        )
    return table(
        (
            "Project",
            "Source files",
            "Source findings",
            "Old exit",
            "Combined exit",
            "Native findings",
            "Incomplete checks",
        ),
        rows,
    )


def orchestration(data: Record) -> str:
    rows = []
    for project in PROJECTS:
        case = data[project]
        # Both intervals are measured with the same monotonic clock and
        # resource counters. The native interval is nested within combined.
        samples = []
        pairs = zip(
            group(case, "combined"),
            group(case, "native"),
            group(case, "preview"),
            group(case, "verify"),
            strict=True,
        )
        for total, native, preview, verify in pairs:
            samples.append(
                [total[0] - native[0], total[1] - native[1], max(preview[2], verify[2])]
            )
        rows.append([project, *stats(samples)])
    return table(("Project", *HEADERS), rows)


def projects(data: Record) -> str:
    rows = []
    jobs = []
    for project in PROJECTS:
        run = data[project]
        if run["tree"] != TREES[project]:
            raise ValueError("unexpected project snapshot")
        for phase in ("existing", "native", "preview", "verify", "combined"):
            rows.append([project, phase, *stats(group(run, phase))])
        for job in run["jobs"]:
            engine = job["engine"]
            codes = {row[0] for row in run[engine]}
            if len(codes) != 1:
                raise ValueError("unstable tool exit")
            init = run["initialization_ms"][engine]
            jobs.append(
                [
                    project,
                    engine,
                    str(job["files"]),
                    str(codes.pop()),
                    f"{init[0]:.1f}",
                    f"{statistics.median(init[1:]):.1f}",
                    *stats(group(run, engine)),
                ]
            )
    return "\n\n".join(
        [
            table(("Project", "Phase", *HEADERS), rows),
            "### Individual native processes",
            "Initialization includes version checks, config preparation and the independent Cargo target inventory where needed. Command samples exclude this initialization.",
            table(
                (
                    "Project",
                    "Engine",
                    "Files",
                    "Exit",
                    "First init",
                    "Warm init",
                    *HEADERS,
                ),
                jobs,
            ),
        ]
    )


def seeds(data: Record) -> str:
    results = []
    runs = []
    for case in ("native-python", "native-protected", "clean", "modular"):
        for state in ("healthy", "violations"):
            name = f"{case}-{state}"
            sample = data[name]
            labels = sample["labels"]
            results.append(
                [
                    name,
                    str(len(labels["expected"])),
                    *[
                        str(labels[k])
                        for k in ("native", "existing", "combined", "false_positives")
                    ],
                ]
            )
            if (
                labels["combined"] != len(labels["expected"])
                or labels["native"] != len(labels["native_observations"])
                or labels["native_observations"]
                != [
                    label
                    for label in labels["expected"]
                    if label[0] not in {"source", "cargo-metadata"}
                ]
                or labels["existing"]
                != sum(label[0] == "source" for label in labels["expected"])
                or labels["false_positives"]
            ):
                raise ValueError(f"unexpected labels for {name}")
            for phase in (
                "existing",
                "native",
                "plan",
                "test_signature",
                "verify",
                "combined",
            ):
                runs.append([name, phase, *stats(group(sample["samples"], phase))])
    return "\n\n".join(
        [
            table(
                (
                    "Case",
                    "Expected",
                    "Native",
                    "Existing",
                    "Combined",
                    "Additional labels",
                ),
                results,
            ),
            table(("Case", "Phase", *HEADERS), runs),
        ]
    )


def startup(data: Record) -> str:
    rows = []
    for phase in ("startup", "graph"):
        for key, sample in sorted(data[phase].items()):
            rows.append([phase, key, *stats(sample["samples"])])
    return table(("Action", "Command", *HEADERS), rows)


def profiles(data: Record) -> str:
    rows = []
    names = (
        "source_candidate",
        "inventory_commits",
        "base_policy",
        "materialize_commits",
        "discovery",
        "source_reading",
        "parsing",
        "scoring_and_token_collection",
        "repository_matching",
    )
    for project in PROJECTS:
        for side in ("before", "after"):
            profile = data[project]["samples"][side + "_profile"]
            values = profile["stages_ns"]
            rows.append(
                [
                    project,
                    side,
                    f"{profile['total_ns'] / 1e6:.1f}",
                    *[f"{values[k] / 1e6:.1f}" if k in values else "—" for k in names],
                ]
            )
    return table(
        (
            "Project",
            "Build",
            "Total",
            "Merge",
            "Inventory",
            "Policy",
            "Copy",
            "Discovery",
            "Read",
            "Parse",
            "Score",
            "Match",
        ),
        rows,
    )


def scheduling(data: Record) -> str:
    """Compare two release builds with snapshot and initial binary order fixed."""
    rows = []
    versions = {"before": data["static"], "after": data["queue"]}
    reverse = {"before": data["queue"], "after": data["static"]}
    for command in ("samples", "scan", "compare"):
        category = "pr" if command == "samples" else "scanner"
        a, b = data[category]
        if a["sha256"] != versions or b["sha256"] != reverse:
            raise ValueError("unexpected worker comparison builds")
        for project in PROJECTS:
            left, right = (run[project][command] for run in (a, b))
            for run in (a, b):
                group = run[project][command]
                expected = int(category == "pr")
                if (
                    run[project]["tree"] != TREES[project]
                    or group["exit"] != expected
                    or group["findings"] != expected
                    or len(group["before"]) != 6
                    or len(group["after"]) != 6
                ):
                    raise ValueError("worker comparison workload changed")
            static = left["before"][1:] + right["after"][1:]
            queue = left["after"][1:] + right["before"][1:]
            row = [project, left["command"][1]]
            for index in range(3):
                for samples in (static, queue):
                    scale = 1024 if index == 2 else 1
                    mid = statistics.median(sample[index] for sample in samples) / scale
                    row.append(f"{mid:.1f}")
            faster = sum(
                new[0] < old[0] for old, new in zip(static, queue, strict=True)
            )
            rows.append([*row, f"{faster}/{len(queue)}"])
    return table(
        (
            "Project",
            "Command",
            "Static wall",
            "Queue wall",
            "Static CPU",
            "Queue CPU",
            "Static MiB",
            "Queue MiB",
            "Queue faster",
        ),
        rows,
    )


def same_pr(pr: Record, repeat: Record) -> None:
    if repeat["sha256"]["before"] != pr["sha256"]["before"]:
        raise ValueError("the PR comparison used a different original release")
    for project in PROJECTS:
        left, right = pr[project], repeat[project]
        if any(
            left[key] != right[key]
            for key in (
                "tree",
                "candidate_tree",
                "path",
                "original_sha256",
                "changed_sha256",
            )
        ):
            raise ValueError("the PR repeat used a different input")
        if any(
            left["samples"][key] != right["samples"][key]
            for key in (
                "observed",
                "categories",
                "files",
                "findings",
                "exit",
                "command",
                "stdout_sha256",
            )
        ):
            raise ValueError("the PR repeat produced a different verdict")


def render() -> str:
    scanner = dataset("scanner")
    pr = dataset("pr")
    repeat = dataset("pr_repeat")
    if repeat["sha256"] != pr["sha256"]:
        raise ValueError("the PR repeat used different release binaries")
    history = dataset("pr_history")
    if history["pr"]["sha256"] != history["pr_repeat"]["sha256"]:
        raise ValueError("the historical PR repeat used different release binaries")
    for run in (repeat, history["pr"], history["pr_repeat"]):
        same_pr(pr, run)
    recordings = dataset("projects")
    controls = dataset("seeds")
    graph = dataset("python_graph")
    if (
        graph["after"] != pr["sha256"]["after"]
        or graph["tree"] != TREES["product-tree"]
        or graph["python_files"] - graph["internal_modules"]
        != graph["omitted_migrations"]
        or graph["omitted_migrations"] != 48
        or graph["preview_exit"] != {"original": 2, "builtins": 2}
    ):
        raise ValueError("Python graph scope or verdict changed")
    typed = dataset("typed")
    if (
        typed["after"] != pr["sha256"]["after"]
        or typed["tree"] != TREES["product-tree"]
        or typed["gate_exit"] != 2
        or typed["uncovered"] != 0
    ):
        raise ValueError("type-aware probe disagrees with claimed coverage")
    workers = {
        d["worker"] for d in (controls, typed, dataset("startup"), *recordings.values())
    }
    worker = dataset("worker-coverage")
    if workers != {worker["sha256"]}:
        raise ValueError("mixed native collectors in timing and coverage data")
    counts = worker["summary"]
    if (
        counts["covered_lines"] != len(worker["executed_lines"])
        or counts["covered_branches"] != len(worker["executed_branches"])
        or counts["missing_lines"] != len(worker["missing_lines"])
        or counts["missing_branches"] != len(worker["missing_branches"])
        or counts["num_statements"] != counts["covered_lines"] + counts["missing_lines"]
        or counts["num_branches"]
        != counts["covered_branches"] + counts["missing_branches"]
    ):
        raise ValueError("inconsistent collector coverage")
    for project in PROJECTS:
        for side in ("before", "after"):
            reference = pr["sha256"][side]
            if not all(
                d[side] == reference
                for d in (scanner["sha256"], recordings[project], controls)
            ):
                raise ValueError("main tables must use the same release binaries")
    return (
        "\n\n".join(
            [
                "# Local measurements",
                "Read [the methodology and limitations](README.md) before comparing rows. Times are milliseconds. First is one process-cold run. Warm is the median of the subsequent runs and range is the warm minimum and maximum. MiB is the largest measured command RSS. See the [raw samples](results) for exact values, scope hashes, stage timings and machine load.",
                "## One changed function through Source",
                source(pr, "samples"),
                "### Source stage profile",
                "A separate instrumented pass per binary. Parallel spans can overlap. A dash means no instrumentation for that stage.",
                profiles(pr),
                "### Independent PR repeat",
                "The same two releases and pairs of trees were run again in another load window. This time there are five warm pairs. The first table remains the primary sample. The repeat tests sensitivity to load and sample count.",
                source(repeat, "samples"),
                "## Same-tree comparisons",
                source(scanner, "compare"),
                "## Standalone scans",
                source(scanner, "scan"),
                "## CLI version only",
                source(scanner, "startup"),
                "## Native and combined checks on reviewed snapshots",
                outcomes(recordings),
                "Each status applies only to the engine subset and files in the [scope description](README.md#native-coverage-limits). The separate type-aware Product Tree probe and both Python graph previews returned 2.",
                "### Combined pipeline outside the native interval",
                "Subtract the nested native interval within each individual sample before calculating medians. Wall time and CPU include planning, local test signing, the source comparison and verification. MiB is the larger of the preview and verification peaks. It excludes native commands and signing.",
                orchestration(recordings),
                "### Phase measurements",
                projects(recordings),
                "## Seeded defects and healthy controls",
                seeds(controls),
                "## Engine startup and architecture jobs",
                startup(dataset("startup")),
                "## Scanner worker comparison",
                "Warm medians across both execution orders. Each order has one excluded first run followed by five warm pairs with alternating binary order. The last column counts pairs in which the shared queue had lower wall time. See [the recorded builds and workloads](results/scheduling.json).",
                scheduling(dataset("scheduling")),
                "## Earlier one-file PR measurements",
                f"These two samples compare the same original binary with `{history['candidate']}`. The last Rust change since this earlier run concerned the opt-in Cargo verifier. The Source scanner produced exactly the same bytes across all four series. Keep the samples separate to see the effect of host variability. See [the earlier records](results/pr_history.json) for binary digests and load averages.",
                source(history["pr"], "samples"),
                "### Independent repeat on the earlier build",
                source(history["pr_repeat"], "samples"),
                "## Earlier experiment with batched protected reads",
                "This experiment uses the two historical development builds identified in the [methodology](README.md).",
                replay(dataset("replay")),
            ]
        )
        + "\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    target = HERE / "measurements.md"
    result = render()
    if args.check:
        if result != target.read_text():
            raise SystemExit("measurement tables need regeneration")
    else:
        target.write_text(result)
