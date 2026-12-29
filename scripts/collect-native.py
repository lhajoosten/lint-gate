#!/usr/bin/env python3
"""Unsigned producer for a disposable, offline, credential-free Linux worker.

The protected broker supplies the plan and verifies the worker image independently.
Never mount a signing key here. In particular Clippy can execute build dependencies.
"""

import argparse
import hashlib
import json
import os
import re
import selectors
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

LIMIT = 8 * 1024 * 1024
TOOLS = {
    "ruff": ("ruff", "--version"),
    "ty": ("ty", "--version"),
    "oxlint": ("oxlint", "--version"),
    "eslint": ("eslint", "--version"),
    "clippy": ("cargo", "clippy", "--version"),
    "cargo-metadata": ("cargo", "--version"),
    "dependency-cruiser": ("depcruise", "--version"),
    "import-linter": ("lint-imports", "--version"),
}
SUITES = {"http": "http.json", "adapter": "adapter.json", "coverage": "coverage.info"}
type Job = dict[str, Any]


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def safe_path(name: str) -> bool:
    return (
        not name.startswith("-")
        and not any(
            part in {"", ".", "..", ".git", "node_modules", ".venv"}
            for part in name.split("/")
        )
        and "\\" not in name
        and ":" not in name
        and name.isprintable()
    )


def cargo_config(name: str, data: bytes) -> bool:
    """Drop only alias tables in disposable Cargo views. Never load candidate Cargo settings."""
    if Path(name).parts[-2:] not in {(".cargo", "config"), (".cargo", "config.toml")}:
        return False
    parsed = tomllib.loads(data.decode())
    require(
        set(parsed) == {"alias"} and isinstance(parsed["alias"], dict),
        "Cargo configuration requires a reviewed runner environment",
    )
    return True


def export(repo: Path, revision: str, root: Path, *, cargo: bool = False) -> None:
    """Materialize committed regular blobs without checkout filters or archive substitutions."""
    require(
        re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}", revision) is not None,
        "invalid revision",
    )
    git = ["git", "--no-optional-locks", "--no-replace-objects", "-C", str(repo)]
    rows = subprocess.check_output([*git, "ls-tree", "-rz", revision]).split(b"\0")
    require(rows.pop() == b"" and all(rows), "truncated or malformed Git inventory")
    total = 0
    with subprocess.Popen(
        [*git, "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as reader:
        assert reader.stdout and reader.stdin
        try:
            for row in rows:
                metadata, path = row.split(b"\t", 1)
                mode, kind, oid = metadata.split()
                name = path.decode()
                require(
                    mode in {b"100644", b"100755"} and kind == b"blob",
                    "unsupported Git entry",
                )
                require(safe_path(name), f"unsupported path {name!r}")
                reader.stdin.write(oid + b"\n")
                reader.stdin.flush()
                actual, kind, count = reader.stdout.readline().split()
                total += int(count)
                require(
                    actual == oid and kind == b"blob" and total <= 256 * 1024**2,
                    "invalid or oversized tree",
                )
                data = reader.stdout.read(int(count))
                require(
                    len(data) == int(count) and reader.stdout.read(1) == b"\n",
                    "short Git blob",
                )
                if cargo and cargo_config(name, data):
                    continue
                file = root / name
                file.parent.mkdir(parents=True, exist_ok=True)
                with file.open("xb") as writer:
                    writer.write(data)
        finally:
            reader.stdin.close()
            reader.stdout.close()
        require(reader.wait() == 0, "could not export candidate")


def expected_stderr(argv: list[str], status: int, errors: bytes) -> bool:
    if argv[:2] != ["cargo", "clippy"] or status != 101:
        return False
    return all(
        line == b"warning: build failed, waiting for other jobs to finish..."
        or re.fullmatch(
            rb"error: could not compile .+ due to [0-9]+ previous errors?", line
        )
        is not None
        for line in errors.splitlines()
    )


def invoke(
    argv: list[str], cwd: Path, env: dict[str, str], timeout: float
) -> tuple[int, str]:
    """Bound both pipes and kill the entire process group on error or timeout."""
    deadline = time.monotonic() + timeout
    with (
        subprocess.Popen(
            argv,
            cwd=cwd,
            stdin=subprocess.DEVNULL,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        ) as proc,
        selectors.DefaultSelector() as streams,
    ):
        assert proc.stdout and proc.stderr
        output = bytearray()
        errors = bytearray()
        streams.register(proc.stdout, selectors.EVENT_READ, output)
        streams.register(proc.stderr, selectors.EVENT_READ, errors)
        try:
            while streams.get_map():
                events = streams.select(max(0, deadline - time.monotonic()))
                if not events or time.monotonic() >= deadline:
                    raise TimeoutError(f"{argv[0]} timed out")
                for key, _ in events:
                    block = os.read(key.fd, 65536)
                    if block:
                        key.data.extend(block)
                        require(len(key.data) <= LIMIT, "engine output over budget")
                    else:
                        streams.unregister(key.fd)
            status = proc.wait(timeout=max(0, deadline - time.monotonic()))
        finally:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        if errors and not expected_stderr(argv, status, bytes(errors)):
            raise ValueError(
                f"{argv[:2]!r} emitted unexpected stderr (exit {status}, digest {sha(bytes(errors))})"
            )
        return status, output.decode()


def verify(job: Job, cwd: Path, env: dict[str, str]) -> None:
    engine, version = job["engine"], job["version"]
    args = TOOLS[engine]
    status, actual = invoke(list(args), cwd, env, 30)
    prefix = {
        "oxlint": "Version: ",
        "eslint": "v",
        "clippy": "clippy ",
        "dependency-cruiser": "",
        "cargo-metadata": "cargo ",
    }.get(engine, engine + " ")
    value = actual.strip()
    if engine in {"cargo-metadata", "clippy"}:
        value = value.split(" (")[0]
    require(status == 0 and value == prefix + version, f"{engine} identity mismatch")
    if engine in {"oxlint", "eslint", "dependency-cruiser"}:
        status, node = invoke(["node", "--version"], cwd, env, 30)
        require(status == 0 and node.strip() == "v26.15.1", "Node identity mismatch")
    if job["type_aware"]:
        status, tsrs = invoke(["tsrs", "--version"], cwd, env, 30)
        require(
            status == 0 and tsrs.strip() == job["tsrs_version"],
            "tsrs identity mismatch",
        )


def typescript_projects(
    job: Job,
    repo: Path,
    base: str,
    directory: Path,
    cwd: Path,
    env: dict[str, str],
    deadline: float,
) -> Job:
    """Compare native resolved options and root files without another type check."""
    trusted = directory / "base"
    trusted.mkdir()
    export(repo, base, trusted)
    remaining = LIMIT

    def inspect(root: Path, name: str) -> str:
        nonlocal remaining
        timeout = deadline - time.monotonic()
        require(timeout > 0, "TypeScript inventory timed out")
        command = ["tsrs", "--showConfig", "--project", name]
        status, text = invoke(command, root, env, timeout)
        remaining -= len(text.encode())
        require(
            status == 0 and bool(text.strip()) and remaining >= 0,
            f"TypeScript project inventory failed for {name}",
        )
        return text

    def project(name: str) -> Job:
        return {
            "config": name,
            "base": inspect(trusted / job["root"], name),
            "candidate": inspect(cwd, name),
        }

    root = project("tsconfig.json")
    projects = [root]
    # Only the trusted root can name subsidiary projects, always a literal sibling.
    references = json.loads(root["base"]).get("references", [])
    require(
        isinstance(references, list) and len(references) <= 16,
        "unsupported TypeScript references",
    )
    names: set[str] = set()
    for reference in references:
        path = reference["path"]
        require(isinstance(path, str), "invalid TypeScript project name")
        name = path.removeprefix("./")
        require(
            re.fullmatch(r"tsconfig\.[a-zA-Z0-9._-]+\.json", name) is not None
            and name not in names,
            "expected unique sibling TypeScript projects",
        )
        names.add(name)
        projects.append(project(name))
    return {"version": job["tsrs_version"], "projects": projects}


def target_inventory(cwd: Path, env: dict[str, str]) -> str:
    """Get the workspace targets independently of Clippy's --keep-going result."""
    verify(
        {"engine": "cargo-metadata", "version": "1.101.0", "type_aware": False},
        Path(env["HOME"]),
        env,
    )
    command = [
        "cargo",
        "metadata",
        "--offline",
        "--locked",
        "--quiet",
        "--format-version",
        "1",
        "--no-deps",
    ]
    code, stdout = invoke(command, cwd, env, 120)
    require(code == 0 and bool(stdout.strip()), "Cargo workspace inventory failed")
    return stdout


def native_contracts(job: Job) -> None:
    """Only supported built-ins may be resolved. No custom contract classes."""
    data = tomllib.loads(job["config"])["tool"]["importlinter"]
    require(
        set(data) <= {"root_package", "include_external_packages", "contracts"},
        "unsupported Import Linter settings",
    )
    require(
        data["root_package"] == job["files"][0].split("/")[0],
        "Import Linter root disagrees with scope",
    )
    rules = data["contracts"]
    names = {rule["name"] for rule in rules}
    ids = {rule.get("id", rule["name"]) for rule in rules}
    require(
        len(names) == len(rules) == len(ids) and ids == set(job["rules"]),
        "required native contract names disagree",
    )
    for rule in rules:
        kind = rule["type"]
        keys = {"name", "type", "id"}
        if kind == "forbidden":
            keys.update(
                {"source_modules", "forbidden_modules", "allow_indirect_imports"}
            )
        elif kind == "layers":
            keys.add("layers")
        elif kind == "protected":
            keys.update({"protected_modules", "allowed_importers"})
        else:
            raise ValueError("unsupported native Import Linter contract")
        require(set(rule) <= keys, "unsupported native contract options")


def oxlint_config(content: bytes, workspace: Path | None) -> Path:
    """Oxlint resolves override globs from the configuration file's directory."""
    if workspace is None:
        raise ValueError("Oxlint requires a disposable job root")
    config = json.loads(content)
    require(isinstance(config, dict), "expected an Oxlint JSON object")
    overrides = config.get("overrides", [])
    require(isinstance(overrides, list), "invalid Oxlint overrides")
    common = {"env", "globals", "plugins", "rules", "settings"}
    top = common | {"$schema", "categories", "ignorePatterns", "overrides"}
    # Only native built-ins. Never resolve jsPlugins or extends in a candidate tree.
    require(set(config) <= top, "unsupported Oxlint config or external plugin")
    for override in overrides:
        require(
            isinstance(override, dict) and set(override) <= common | {"files"},
            "unsupported Oxlint override or external plugin",
        )
    # Do not overwrite any candidate file or allow imports of a predictable overlay.
    with tempfile.NamedTemporaryFile(
        dir=workspace, prefix=".lint-gate-", suffix=".json", delete=False
    ) as staged:
        staged.write(content)
        return Path(staged.name)


def invocation(job: Job, directory: Path, workspace: Path | None = None) -> list[str]:
    engine = job["engine"]
    paths = job["files"]
    require(all(safe_path(p) for p in paths), "unsafe engine path")
    suffix = {
        "ty": ".toml",
        "ruff": ".toml",
        "import-linter": ".toml",
        "eslint": ".mjs",
    }
    config = directory / ("config" + suffix.get(engine, ".json"))
    content = job["config"].encode()
    require(
        sha(content) == job["config_sha256"], "native configuration digest mismatch"
    )
    project = (
        engine in {"ruff", "ty"}
        and Path(job.get("config_path", "")).name == "pyproject.toml"
    )
    if project:
        if workspace is None:
            raise ValueError("project settings require a disposable workspace")
        # ty forbids pyproject.toml with --config-file. Use its native project
        # discovery against the protected bytes at the exact declared root.
        config = workspace / "pyproject.toml"
        require(
            not config.is_symlink()
            and (engine != "ty" or not (workspace / "ty.toml").exists()),
            "ambiguous Python project settings",
        )
        native = tomllib.loads(content.decode())["tool"][engine]
        require(isinstance(native, dict), "missing Python project section")
    if engine == "oxlint":
        config = oxlint_config(content, workspace)
    else:
        config.write_bytes(content)
    options = ["--config", str(config)]
    if engine == "ruff":
        return [
            "ruff",
            "check",
            "--no-cache",
            "--no-fix",
            "--no-fix-only",
            "--no-force-exclude",
            "--no-respect-gitignore",
            "--output-format",
            "json",
            *options,
            "--",
            *paths,
        ]
    if engine == "ty":
        settings = ["--project", "."] if project else ["--config-file", str(config)]
        return [
            "ty",
            "check",
            "--no-progress",
            "--no-respect-ignore-files",
            "--no-force-exclude",
            "--include-scripts",
            "--error-on-warning",
            *settings,
            "--config",
            "analysis.respect-type-ignore-comments=false",
            "--error",
            "import-not-found",
            "--output-format",
            "sarif",
            "--",
            *paths,
        ]
    if engine == "oxlint":
        typed = ["--type-aware", "--type-check"] if job["type_aware"] else []
        return [
            "oxlint",
            "--disable-nested-config",
            "--no-ignore",
            "--threads=2",
            *options,
            "--format",
            "json",
            *typed,
            "--",
            *paths,
        ]
    if engine == "eslint":
        return [
            "eslint",
            "--no-config-lookup",
            "--no-ignore",
            "--no-inline-config",
            *options,
            "--format",
            "json",
            "--",
            *paths,
        ]
    if engine == "dependency-cruiser":
        return [
            "depcruise",
            *options,
            "--output-type",
            "json",
            *sorted(job["profile"]["roles"]),
        ]
    if engine == "import-linter":
        if "profile" not in job:
            native_contracts(job)
        return ["lint-imports", "--no-logo", "--no-cache", str(config)]
    if engine == "cargo-metadata":
        return [
            "cargo",
            "metadata",
            "--quiet",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--all-features",
        ]
    if engine == "clippy":
        return [
            "cargo",
            "clippy",
            "--offline",
            "--locked",
            "--workspace",
            "--all-targets",
            "--keep-going",
            "--quiet",
            "--message-format=json",
            "--",
            "-D",
            "warnings",
        ]
    raise ValueError("unapproved engine")


def collect(
    job: Job, repo: Path, base: str, revision: str, home: Path, env: dict[str, str]
) -> Job:
    require(job["root"] == "." or safe_path(job["root"]), "unsafe scope")
    with tempfile.TemporaryDirectory(dir=home) as temporary:
        directory = Path(temporary)
        tree = directory / "tree"
        tree.mkdir()
        export(
            repo, revision, tree, cargo=job["engine"] in {"cargo-metadata", "clippy"}
        )
        cwd = tree / job["root"]
        env = {
            **env,
            "HOME": str(directory),
            "TMPDIR": str(directory),
            "CARGO_TARGET_DIR": str(directory / "target"),
        }
        start = time.monotonic_ns()
        verify(job, directory, env)
        command = invocation(job, directory, cwd)
        inspection = (
            typescript_projects(
                job,
                repo,
                base,
                directory,
                cwd,
                env,
                start / 1_000_000_000 + job["timeout_ms"] / 1000,
            )
            if job["type_aware"]
            else None
        )
        inventory = target_inventory(cwd, env) if job["engine"] == "clippy" else None
        remaining = (
            job["timeout_ms"] / 1000 - (time.monotonic_ns() - start) / 1_000_000_000
        )
        require(remaining > 0, "engine initialization timed out")
        status, stdout = invoke(command, cwd, env, remaining)
        elapsed = (time.monotonic_ns() - start) // 1_000_000
        require(elapsed < job["timeout_ms"], "engine over time budget")
        keys = ["id", "engine", "version", "config_sha256", "scope_sha256"]
        result = {key: job[key] for key in keys}
        if inspection is not None:
            result["typescript"] = inspection
        if inventory is not None:
            result["cargo_inventory"] = inventory
        result.update(
            workspace=str(cwd), stdout=stdout, exit_code=status, elapsed_ms=elapsed
        )
        return result


def test_results(plan: Job, directory: Path | None) -> list[Job]:
    results = []
    for suite, digest in plan["tests"].items():
        if not directory:
            raise ValueError("missing protected test evidence directory")
        file = directory / SUITES[suite]
        require(
            file.is_file() and not file.is_symlink() and file.stat().st_size <= LIMIT,
            "invalid evidence",
        )
        results.append(
            {"suite": suite, "policy_sha256": digest, "evidence": file.read_text()}
        )
    return results


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument(
        "--runner-sha256",
        required=True,
        help="independently verified immutable worker digest",
    )
    parser.add_argument("--tests", type=Path)
    parser.add_argument(
        "--only",
        metavar="JOB_ID",
        help="emit one unsigned job for independent broker assembly",
    )
    args = parser.parse_args()
    require(os.geteuid() != 0, "run only in an unprivileged offline sandbox")
    require((3, 14) <= sys.version_info[:2] < (4, 0), "Python 3.14+ required")
    preview = json.loads(args.plan.read_bytes())
    plan = preview["plan"]
    require(
        preview["status"] == "preview" and plan["schema"] == 1, "expected a check plan"
    )
    canonical = json.dumps(plan, ensure_ascii=False, separators=(",", ":")).encode()
    require(sha(canonical) == preview["plan_sha256"], "plan digest mismatch")
    require(args.runner_sha256 == plan["runner_sha256"], "unexpected worker")
    require(
        all(Path(p).is_absolute() for p in os.environ["PATH"].split(os.pathsep)),
        "unsafe PATH",
    )
    with tempfile.TemporaryDirectory() as temporary:
        home = Path(temporary)
        env = {
            "PATH": os.environ["PATH"],
            "NO_COLOR": "1",
            "COLUMNS": "2048",
            "PYTHONNOUSERSITE": "1",
            "CARGO_NET_OFFLINE": "true",
            "CARGO_BUILD_JOBS": "2",
            "RAYON_NUM_THREADS": "2",
        }
        if cargo_home := os.getenv("CARGO_HOME"):
            env["CARGO_HOME"] = str(Path(cargo_home).resolve(strict=True))

        def produce(job: Job) -> Job:
            return collect(job, args.repo, plan["base"], plan["candidate"], home, env)

        if args.only is not None:
            jobs = [job for job in plan["jobs"] if job["id"] == args.only]
            require(
                len(jobs) == 1 and args.tests is None,
                "expected one reviewed job without test evidence",
            )
            print(
                json.dumps(produce(jobs[0]), ensure_ascii=False, separators=(",", ":"))
            )
            return
        # Local convenience for reviewed sources only. In protected CI use
        # --only in an independent worker per job. Never co-locate broker keys.
        with ThreadPoolExecutor(max_workers=2) as workers:
            runs = list(workers.map(produce, plan["jobs"]))
    result = {
        key: plan[key] for key in ("schema", "base", "candidate", "runner_sha256")
    }
    result.update(
        plan_sha256=preview["plan_sha256"],
        runs=runs,
        tests=test_results(plan, args.tests),
    )
    print(json.dumps(result, ensure_ascii=False, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        OSError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"native collection incomplete: {exc}", file=sys.stderr)
        sys.exit(2)
