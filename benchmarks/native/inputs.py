"""Record the read-only Python dependency closure without publishing local paths."""

import argparse
import hashlib
import json
from importlib.metadata import distributions
from pathlib import Path
from typing import Any


def describe(root: Path) -> dict[str, Any]:
    digest = hashlib.sha256()
    files, size = 0, 0
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError("use an independent dependency copy without links")
        if not path.is_file() or path.suffix == ".pyc":
            continue
        name = path.relative_to(root).as_posix()
        content = path.read_bytes()
        digest.update(name.encode() + b"\0" + hashlib.sha256(content).digest())
        files += 1
        size += len(content)
    return {
        "description": "CPython 3.14 extra search path for ty",
        "digest": "SHA-256 over sorted relative paths, NUL and binary SHA-256 per regular file, excluding .pyc",
        "sha256": digest.hexdigest(),
        "files": files,
        "bytes": size,
        "distributions": sorted(
            f"{d.name}=={d.version}" for d in distributions(path=[str(root)])
        ),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--extras", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = describe(args.extras.resolve(strict=True))
    args.output.write_text(json.dumps(result, indent=2) + "\n")
