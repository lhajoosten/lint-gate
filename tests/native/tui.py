"""Replay saved check v1 documents and exercise the Linux terminal lifecycle."""

import argparse
import json
import os
import pty
import select
import signal
import subprocess
import tempfile
import termios
import time
from pathlib import Path

if not __debug__:
    raise SystemExit(2)


def document() -> dict[str, object]:
    tool = {"engine": "dependency-cruiser", "version": "18.9.1"}
    finding = dict(
        **tool,
        job="graph",
        path="src/x.ts",
        rule="edge",
        severity="error",
        native_severity="error",
        start={"line": 3, "column": 1},
        message="unsafe\x1b]52;c;x\x07\n\u202e",
        dependency_path=["core", "api"],
    )
    engine = dict(
        **tool,
        id="graph",
        status="blocking",
        files=2,
        scope_sha256="3" * 64,
        config_sha256="4" * 64,
    )
    source = {
        "mode": "strict",
        "files_scanned": 2,
        "diagnostics": [],
        "findings": [],
        "comparison": {
            "status": "complete",
            "base_diagnostics": [],
            "base_revision": "b" * 40,
            "candidate_revision": "c" * 40,
        },
    }
    return {
        "format_version": 1,
        "base": "b" * 40,
        "candidate": "c" * 40,
        "plan_sha256": "a" * 64,
        "status": "blocking",
        "engines": [engine],
        "findings": [finding],
        "diagnostics": [],
        "tests": [],
        "source": source,
    }


def check(cmd: list[str], code: int, valid: bool = True) -> bytes:
    result = subprocess.run(cmd, check=False, capture_output=True, timeout=5)
    assert result.returncode == code, (cmd, result.stderr)
    assert bool(result.stdout) == valid and bool(result.stderr) != valid, (
        cmd,
        result.stderr,
    )
    assert b"\x1b" not in result.stdout + result.stderr
    return result.stdout


def plain(cmd: list[str], root: Path) -> None:
    old = root / "old.json"
    old.write_text(json.dumps(document()))
    new = root / "new.json"
    data = document()
    findings = data["findings"]
    assert isinstance(findings, list)
    findings.append(findings[0])
    new.write_text(json.dumps(data))
    output = check([*cmd, str(new), "--before", str(old), "--plain"], 1)
    assert output.count(b"+ error") == output.count(b"= error") == 1
    assert b"src/x.ts:3:1" in output and b"core -> api" in output
    assert b"\\u{202e}" in output and b"\\u{a}" in output
    assert b"- error" in check([*cmd, str(old), "--before", str(new)], 1)
    link = root / "link"
    link.symlink_to(old)
    check([*cmd, str(link)], 2, False)
    for invalid in (
        "{",
        "x" * (8388608 + 1),
        json.dumps(data | {"status": "passed"}),
        json.dumps(data | {"format_version": 2}),
        json.dumps(data | {"engines": []}),
        json.dumps(data | {"findings": []}),
    ):
        new.write_text(invalid)
        check([*cmd, str(old), "--before", str(new)], 2, False)


def until(fd: int, word: bytes) -> bytes:
    buf = bytearray()
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if select.select([fd], [], [], 0.1)[0]:
            buf.extend(os.read(fd, 65536))
            if word in buf:
                return bytes(buf)
    raise AssertionError((word, buf[-150:]))


def session(cmd: list[str], quit_key: bytes | signal.Signals) -> None:
    master, slave = pty.openpty()
    initial = termios.tcgetattr(slave)
    termios.tcsetwinsize(slave, (25, 125))
    env = dict(os.environ, TERM="xterm-256color")
    proc = subprocess.Popen(
        cmd,
        start_new_session=True,
        stdin=slave,
        stdout=slave,
        stderr=subprocess.PIPE,
        env=env,
    )
    try:
        assert b"\x1b[?1049h" in until(master, b"unsafe")
        os.write(master, b"\t")
        until(master, b"policy")
        os.write(master, b"\tjkgf/edge\r\r")
        until(master, b"unsafe")
        termios.tcsetwinsize(slave, (5, 28))
        os.kill(proc.pid, signal.SIGWINCH)
        until(master, b"Resize")
        termios.tcsetwinsize(slave, (20, 72))
        os.kill(proc.pid, signal.SIGWINCH)
        until(master, b"unsafe")
        if isinstance(quit_key, bytes):
            os.write(master, quit_key)
        else:
            proc.send_signal(quit_key)
            assert proc.wait(timeout=5) == 2
            assert termios.tcgetattr(slave) == initial
        tail = until(master, b"\x1b[?1049l")
        assert b"\x1b[?25h" in tail
        assert proc.wait(timeout=5) == (1 if isinstance(quit_key, bytes) else 2)
        assert termios.tcgetattr(slave) == initial
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.communicate(timeout=5)
        os.close(slave)
        os.close(master)


def failed_output(cmd: list[str]) -> None:
    master, slave = pty.openpty()
    initial = termios.tcgetattr(slave)
    fd = os.open(os.ttyname(slave), os.O_WRONLY | os.O_NONBLOCK | os.O_NOCTTY)
    try:
        termios.tcflow(slave, termios.TCOOFF)
        result = subprocess.run(
            cmd,
            check=False,
            start_new_session=True,
            stdin=slave,
            stdout=fd,
            stderr=subprocess.PIPE,
            timeout=5,
            env=dict(os.environ, TERM="xterm-256color"),
        )
        assert result.returncode == 2, result.stderr
        assert termios.tcgetattr(slave) == initial
    finally:
        termios.tcflow(slave, termios.TCOON)
        os.close(fd)
        os.close(slave)
        os.close(master)


def replay(cmd: list[str], root: Path) -> None:
    codes = {"passed": 0, "blocking": 1, "preview": 2, "incomplete": 2}
    files = [
        p
        for d in [root, *root.iterdir()]
        if d.is_dir()
        for pattern in ("*report.json", "*plan.json")
        for p in d.glob(pattern)
    ]
    assert files
    for path in files:
        status = json.loads(path.read_bytes())["status"]
        assert status.encode() in check([*cmd, str(path)], codes[status])
    print(f"{len(files)} documents replayed")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--fixtures", type=Path, action="append", default=[])
    args = parser.parse_args()
    cmd = [str(args.cli.resolve()), "tui"]
    with tempfile.TemporaryDirectory() as tmp:
        plain(cmd, Path(tmp))
        interactive = [*cmd, str(Path(tmp) / "old.json")]
        session(interactive, b"q")
        session(interactive, b"\r/\x03")
        for sig in (signal.SIGINT, signal.SIGTERM):
            session(interactive, sig)
        failed_output(interactive)
        print("plain, invalid inputs, quit, Ctrl-C, resize and I/O checks passed")
    for root in args.fixtures:
        replay(cmd, root)


if __name__ == "__main__":
    main()
