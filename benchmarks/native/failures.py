"""Check late writes and omitted Cargo registrations in disposable Linux processes."""

import argparse
import json
import os
import resource
import runpy
import signal
import subprocess
import tempfile
from pathlib import Path

from workloads import FIXTURE, ROOT

LIMIT = 256 * 1024


def limit_writes() -> None:
    # Only the single-threaded harness's child is constrained. Ignoring SIGXFSZ
    # makes the kernel return EFBIG so both CLI error contracts are observable.
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (LIMIT, LIMIT))


def exercise(command: list[str], *, signed: bool) -> None:
    for limited in (False, True):
        result = subprocess.run(
            command,
            env={**os.environ, "LC_ALL": "C"},
            capture_output=True,
            check=False,
            preexec_fn=limit_writes if limited else None,
        )
        assert result.returncode == (2 if limited else 0), (
            result.returncode,
            result.stdout[:200],
            result.stderr[:200],
        )
        if signed:
            assert not result.stderr
            report = json.loads(result.stdout)
            assert report["status"] == ("incomplete" if limited else "passed")
            assert report["engines"][0]["status"] == "passed"
            if limited:
                assert [s["suite"] for s in report["tests"]] == ["coverage"]
                assert "os error 27" in str(report["diagnostics"]), report[
                    "diagnostics"
                ]
        elif limited:
            assert not result.stdout and b"os error 27" in result.stderr, result.stderr
        else:
            assert not result.stderr
            assert json.loads(result.stdout)["comparison"]["status"] == "complete"
        print(
            command[1],
            "limited" if limited else "control",
            result.returncode,
            flush=True,
        )


def proof(cli: str, fixture: Path, temp: Path) -> None:
    record = json.loads((fixture / "healthy-evidence.json").read_bytes())
    # JSON permits trailing whitespace. Keep the exact semantic response and
    # require the verifier to process it successfully without the write limit.
    http = next(s for s in record["tests"] if s["suite"] == "http")
    http["evidence"] += " " * (LIMIT + 1)
    evidence = temp / "receipt.json"
    signature = temp / "receipt.sig"
    evidence.write_text(json.dumps(record))
    subprocess.run(
        [
            "openssl",
            "pkeyutl",
            "-sign",
            "-rawin",
            "-inkey",
            fixture / "test.key",
            "-in",
            evidence,
            "-out",
            signature,
        ],
        check=True,
    )
    exercise(
        [
            cli,
            "check",
            "--root",
            str(fixture / "repo"),
            "--base",
            record["base"],
            "--candidate",
            record["candidate"],
            "--evidence",
            str(evidence),
            "--signature",
            str(signature),
        ],
        signed=True,
    )


def tree(cli: str, repo: Path) -> None:
    repo.mkdir()

    FIXTURE["git"](repo, "init", "--quiet")
    (repo / ".lint-action.json").write_text('{"mode":"strict","limits":{"python":12}}')
    (repo / "app.py").write_text("value = 1\n")
    base = FIXTURE["commit"](repo, "base")
    (repo / "additional.txt").write_bytes(b"x" * (LIMIT + 1))
    head = FIXTURE["commit"](repo, "an unrelated blob")
    exercise(
        [cli, "source-scan", "--root", str(repo), "--base", base, "--head", head],
        signed=False,
    )


def registration(cli: Path, folder: Path, legacy: bool) -> None:
    """A missing workspace root is excusable only for a virtual manifest."""
    root, runtime = FIXTURE["clippy_fixture"](folder)
    manifest = '[package]\nname="owner"\nversion="0.0.1"\nedition="2021"\n'
    nested = manifest.replace("owner", "child")
    if legacy:
        # Cargo no longer accepts this alias on edition 2024.
        manifest = manifest.replace("[package]", "[project]") + (
            '[workspace]\nmembers=["child"]\nresolver="3"\n'
        )
    write = FIXTURE["write"]
    write(root, "rust/Cargo.toml", manifest)
    write(root, "rust/child/Cargo.toml", nested)
    write(root, "rust/src/lib.rs", "pub struct Owner;\n")
    write(root, "rust/child/src/lib.rs", "pub struct Child;\n")
    FIXTURE["lock"](root)
    revision = FIXTURE["commit"](root, "root and nested package")
    report = FIXTURE["check"](
        cli, root, revision, revision, folder, runtime, one=True, incomplete=not legacy
    )
    mutation = runpy.run_path(str(ROOT / "tests/native/mutations.py"))
    if legacy:
        assert report["status"] == "passed"
        mutation["missing_root"](cli, folder)
    else:
        # Cargo's success for the standalone package does not cover its child.
        assert any("omitted rust/child/Cargo.toml" in s for s in report["diagnostics"])
        record = json.loads((folder / "evidence.json").read_bytes())
        [run] = record["runs"]
        assert run["exit_code"] == 0
        data = json.loads(run["cargo_inventory"])
        [package] = data["packages"]
        package["manifest_path"] = run["workspace"] + "/child/Cargo.toml"
        run["cargo_inventory"] = json.dumps(data)
        with tempfile.TemporaryDirectory() as temp:
            omitted = mutation["verify"](cli, folder, Path(temp), record)
        assert any("omitted rust/Cargo.toml" in s for s in omitted["diagnostics"])
    print(folder.name, "omitted root rejected", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument(
        "--fixture",
        type=Path,
        required=True,
        help="qualify.py's combined-evidence fixture",
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        binary = str(args.cli.resolve(strict=True))
        proof(binary, args.fixture.resolve(strict=True), Path(directory))
        tree(binary, Path(directory) / "repo")
        registration(Path(binary), Path(directory) / "legacy", legacy=True)
        registration(Path(binary), Path(directory) / "standalone", legacy=False)
