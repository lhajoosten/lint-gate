"""Seal reviewed, frozen pnpm production installs for the protected Source scanner."""

import hashlib
import json
import shutil
import sys
from pathlib import Path


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def snapshot(root: Path, store: Path) -> tuple[str, str]:
    inputs = ["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"]
    key = digest("".join(digest((root / f).read_bytes()) for f in inputs).encode())
    target = store / key
    if target.exists():
        raise ValueError("use a new store and one install per input set")
    shutil.copytree(
        root / "node_modules",
        target,
        symlinks=True,
        ignore=lambda path, names: (
            {".bin", ".modules.yaml", ".pnpm-workspace-state-v1.json"}
            if Path(path) == root / "node_modules"
            else set()
        ),
    )
    records = []
    for path in sorted(target.rglob("*"), key=lambda p: p.as_posix()):
        name = path.relative_to(target).as_posix()
        if path.is_symlink():
            link = path.readlink()
            if link.is_absolute() or not path.resolve(strict=True).is_relative_to(
                target
            ):
                raise ValueError("external package link")
            records.append(f"L{digest(str(link).encode())} {name}\n")
        elif path.is_file():
            records.append(f"F{digest(path.read_bytes())} {name}\n")
        elif not path.is_dir():
            raise ValueError("unexpected package entry")
    return key, digest("".join(records).encode())


def main() -> None:
    if len(sys.argv) < 3:
        raise SystemExit("usage: freeze-resolver.py NEW_STORE REVIEWED_INSTALL ...")
    store = Path(sys.argv[1]).resolve()
    store.mkdir(mode=0o700)
    print(
        json.dumps(
            dict(snapshot(Path(arg).resolve(), store) for arg in sys.argv[2:]),
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
