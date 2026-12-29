"""Verify or refresh the Linux image's protected source-archive inputs, offline."""

import argparse
import hashlib
import json
import subprocess
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "src/distribution"
SOURCE = ROOT / "scripts/licenses"
PLATFORM = "x86_64-unknown-linux-gnu"
NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
type Package = dict[str, Any]


def packages() -> list[Package]:
    data = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--offline",
                "--locked",
                "--format-version",
                "1",
                "--filter-platform",
                PLATFORM,
            ],
            cwd=ROOT,
        )
    )
    # Include build dependencies and proc macros conservatively. Never remove an
    # upstream alternative just because one of its SPDX choices would suffice.
    crates = [p for p in data["packages"] if p["id"] not in data["workspace_members"]]
    return sorted(crates, key=lambda p: (p["name"], p["version"]))


def notices(package: Package) -> dict[str, bytes]:
    root = Path(package["manifest_path"]).parent
    files = {
        path.relative_to(root).as_posix(): path.read_bytes()
        for path in sorted(root.rglob("*"))
        if path.name.upper().startswith(NAMES) and path.is_file()
    }
    # The published C library crate includes the Unicode license but omits
    # the project's MIT text. This is the notice from its exact upstream tag.
    if package["name"] == "tree-sitter":
        if package["version"] != "0.25.10":
            raise ValueError("review the upstream Tree-sitter license after upgrading")
        files["LICENSE"] = (SOURCE / "tree-sitter-0.25.10.txt").read_bytes()
    if not package["license"] or not any("/" not in name for name in files):
        raise ValueError(f"review license coverage for {package['name']}")
    return files


def generate() -> bytes:
    bodies: dict[bytes, list[str]] = {}
    entries = []
    for p in packages():
        identity = f"{p['name']} {p['version']}"
        entries.append(f"{identity} | {p['license']}")
        for path, raw in notices(p).items():
            text = raw.decode("utf-8").replace("\r\n", "\n")
            body = (
                "\n".join(line.rstrip() for line in text.splitlines()).strip() + "\n"
            ).encode()
            if not body.strip():
                raise ValueError(f"empty notice for {identity}")
            bodies.setdefault(body, []).append(f"{identity} / {path}")
    lines = [
        "Lint Gate | Third-party notices for the Linux CLI",
        "",
        "Generated offline from the locked Linux Cargo dependency graph.",
        "The inventory includes build dependencies and procedural macros.",
        "Identical texts are grouped together. Upstream license choices and",
        "copyright notices belong to the respective contributors.",
        "",
        *entries,
        "",
    ]
    text = "\n".join(lines).encode()
    for body, owners in bodies.items():
        text += b"\n" + b"=" * 76 + b"\n" + ("\n".join(owners) + "\n\n").encode() + body
    return text


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--write",
        action="store_true",
        help="refresh after reviewing the dependency graph",
    )
    args = parser.parse_args()
    outputs = {
        name: (ROOT / name).read_bytes()
        for name in ("LICENSE", "LICENSING.md", "NOTICE")
    }
    outputs["THIRD_PARTY_NOTICES.txt"] = generate()
    if args.write:
        OUT.mkdir(exist_ok=True)
    for name, data in outputs.items():
        file = OUT / name
        if args.write:
            file.write_bytes(data)
        if file.read_bytes() != data:
            raise ValueError(f"stale distribution file {file}")
        print(hashlib.sha256(data).hexdigest(), name)


if __name__ == "__main__":
    main()
