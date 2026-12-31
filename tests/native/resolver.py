"""Linux qualification with an isolated object store and reviewed frozen installs."""

import argparse
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

BASE = "66b341a6ad985d6a614e4a2ab2d015a7d81c2a35"
HEAD = "959c4bec23d936034d55e53d0a0b483b741fa4bd"
FINAL_BASE = "6d843b45f413f0cfb57cdb96e22802636907e13e"
FINAL = "519f0808a7dae8fb040118ca8f287c6f7cf5e444"


def git(*args: str, data: bytes = b"") -> str:
    return (
        subprocess.check_output(
            [
                "git",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "user.name=Control",
                "-c",
                "user.email=control@example.invalid",
                *args,
            ],
            input=data,
        )
        .decode()
        .strip()
    )


def change(path: str, text: str) -> str:
    git("read-tree", FINAL)
    oid = git("hash-object", "-w", "--stdin", data=text.encode())
    git("update-index", "--add", "--cacheinfo", f"100644,{oid},{path}")
    return git("commit-tree", git("write-tree"), "-p", FINAL, "-m", "control")


def scan(cli: Path, base: str, head: str, expected: int, env: dict[str, str]) -> None:
    result = subprocess.run(
        [cli, "source-scan", "--root", ".", "--base", base, "--head", head],
        env=env,
        check=False,
        capture_output=True,
        timeout=120,
    )
    report = json.loads(result.stdout)
    comparison = report["comparison"]
    if result.returncode != expected or comparison["base_revision"] != base:
        raise ValueError((head, result.returncode, report["diagnostics"]))
    if expected == 2:
        if comparison["status"] != "unavailable" or not report["diagnostics"]:
            raise ValueError("missing incomplete diagnostic")
    elif comparison["status"] != "complete" or comparison["base_diagnostics"]:
        raise ValueError("missing comparison")
    if expected == 1 and not any(
        f["rule"] == "dependency-cruiser/domain-no-adapters-application-cli"
        and f["status"] == "blocking"
        for f in report["findings"]
    ):
        raise ValueError("forbidden edge not detected")
    print(head, expected, comparison["status"], len(report["findings"]), flush=True)


def qualify(cli: Path, repo: Path, directory: Path) -> None:
    env = dict(os.environ)
    os.chdir(directory)
    git("init", "-q")
    git("fetch", "-q", str(repo), BASE, HEAD, FINAL_BASE, FINAL)
    scan(cli, BASE, HEAD, 0, env)
    scan(cli, FINAL_BASE, FINAL, 0, env)
    for module in (
        "./missing.ts",
        "nonexistent-package",
        "@oxc-parser/binding-darwin-arm64",
        "../adapters/proposal.ts",
    ):
        candidate = change("src/domain/negative-probe.ts", f'import "{module}";\n')
        scan(cli, FINAL_BASE, candidate, 1 if module.startswith("../") else 2, env)
    scan(cli, FINAL_BASE, change("pnpm-lock.yaml", "# stale\n"), 2, env)
    scan(cli, FINAL_BASE, change("node_modules/bogus/index.js", ""), 2, env)
    original = Path(env["LINT_GATE_NODE_STORE"])
    copy = directory / "copy"
    shutil.copytree(original, copy, symlinks=True)
    env["LINT_GATE_NODE_STORE"] = str(copy)
    for file in copy.glob(
        "*/.pnpm/oxc-parser@*/node_modules/oxc-parser/src-js/bindings.js"
    ):
        file.write_text("changed")
    scan(cli, FINAL_BASE, FINAL, 2, env)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        qualify(args.cli.resolve(), args.repo.resolve(), Path(tmp))
