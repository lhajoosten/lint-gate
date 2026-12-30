"""Replay local synthetic fixtures. A supplied local image also exercises all three exits."""

import argparse
import hashlib
import json
import os
import subprocess
from collections import Counter
from pathlib import Path

if not __debug__:
    raise SystemExit(2)


def run(argv: list[str], expected: int = 0) -> bytes:
    result = subprocess.run(argv, capture_output=True, check=False, timeout=90)
    if result.returncode != expected or result.stderr:
        raise ValueError(
            (argv[0], result.returncode, result.stderr[:300], result.stdout[-350:])
        )
    return result.stdout


def image_check(image: str, cli: str) -> list[str]:
    base = [
        "docker",
        "run",
        "--rm",
        "--pull=never",
        "--network=none",
        "--read-only",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,size=256m",
    ]
    assert run([*base, image, "--version"]) == run([cli, "--version"])
    assert run([*base, "--entrypoint", "id", image, "-u"]).strip() == b"65534"
    for file in ("LICENSE", "NOTICE", "LICENSING.md", "THIRD_PARTY_NOTICES.txt"):
        expected = Path("src/distribution", file).read_bytes()
        assert (
            run(
                [
                    *base,
                    "--entrypoint",
                    "cat",
                    image,
                    "/usr/share/doc/lint-gate/" + file,
                ]
            )
            == expected
        )
    binary = run([*base, "--entrypoint", "cat", image, "/usr/local/bin/lint-gate"])
    assert (
        hashlib.sha256(binary).digest()
        == hashlib.sha256(Path(cli).read_bytes()).digest()
    )
    return [*base, "--user", f"{os.getuid()}:{os.getgid()}"]


def verify(cli: str, fixtures: Path, eslint: Path, image: str | None) -> None:
    box = image_check(image, cli) if image else []
    counts: Counter[int] = Counter()
    for path in sorted(
        [*fixtures.glob("*/*report.json"), *eslint.glob("*report.json")]
    ):
        prefix = path.name.removesuffix("report.json")
        root = path.parent.resolve()
        evidence = root / (prefix + "evidence.json")
        sig = root / (prefix + "signature")
        data = json.loads(path.read_bytes())
        code = {"passed": 0, "blocking": 1, "incomplete": 2}[data["status"]]
        args = [
            "check",
            "--base",
            data["base"],
            "--candidate",
            data["candidate"],
            "--explain",
        ]
        actual = run(
            [
                cli,
                *args,
                "--root",
                str(root / "repo"),
                "--evidence",
                str(evidence),
                "--signature",
                str(sig),
            ],
            code,
        )
        assert actual == path.read_bytes(), path
        if image and root == eslint.resolve():
            # Never mount the fixture signing key or its parent directory.
            mounts = [
                arg
                for src, dst in [
                    (root / "repo", "repo"),
                    (evidence, "receipt"),
                    (sig, "signature"),
                ]
                for arg in ["-v", f"{src}:/{dst}:ro"]
            ]
            assert (
                run(
                    [
                        *box,
                        *mounts,
                        image,
                        *args,
                        "--root",
                        "/repo",
                        "--evidence",
                        "/receipt",
                        "--signature",
                        "/signature",
                    ],
                    code,
                )
                == actual
            )
        counts[code] += 1
    print(counts)
    assert counts == {0: 18, 1: 19, 2: 26}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", required=True)
    parser.add_argument("--fixtures", required=True, type=Path)
    parser.add_argument("--eslint", required=True, type=Path)
    parser.add_argument("--image")
    opts = parser.parse_args()
    verify(opts.cli, opts.fixtures, opts.eslint, opts.image)
