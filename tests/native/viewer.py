"""Signed docs-only check and saved-report controls. Run with the pinned Ruff on PATH."""

import copy
import json
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

if not __debug__:
    raise SystemExit(2)

HERE = Path(__file__).resolve().parent
helpers = runpy.run_path(str(HERE / "qualify.py"))
CLI = Path(sys.argv.pop(1)).resolve()


def signed(directory: Path) -> dict[str, Any]:
    public, runtime = helpers["signing_fixture"](directory)
    root = directory / "repo"
    root.mkdir()
    helpers["git"](root, "init", "-q")
    write = helpers["write"]
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    job = helpers["job"]("ruff", "app", ["F401"], "ruff.toml")
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [job],
            "tests": ["coverage"],
        },
    )
    write(
        root,
        ".lint-gate-coverage.json",
        {"mode": "strict", "minimum": 100, "include": ["app/*.py"]},
    )
    write(root, "ruff.toml", '[lint]\nselect=["F"]\n')
    write(root, "app/main.py", "amount = 0\n")
    base = helpers["commit"](root, "approved")
    write(root, "README.md", "documentation\n")
    write(root, "ruff.toml", "[lint]\nselect=[]\n")
    head = helpers["commit"](root, "docs and proposed config")
    proofs = directory / "proofs"
    write(proofs, "coverage.info", "SF:app/main.py\nDA:1,1\nend_of_record\n")
    return helpers["check"](
        CLI, root, base, head, directory, runtime, proofs=proofs, expected=0
    )


class Viewer(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def view(self, data: dict[str, Any], expected: int) -> str:
        path = self.root / "report.json"
        path.write_text(json.dumps(data))
        proc = subprocess.run(
            [CLI, "tui", path, "--plain"],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        self.assertEqual(proc.returncode, expected, proc.stderr)
        if expected == 2:
            self.assertFalse(proc.stdout)
        return proc.stdout

    def test_no_changed_lines(self) -> None:
        data = signed(self.root / "signed")
        self.assertEqual(data["tests"][0]["report"]["status"], "not_applicable")
        self.assertIn("not_applicable", self.view(data, 0))
        data["tests"][0]["report"]["total"] = 1
        self.view(data, 2)

    def test_inconsistent_report(self) -> None:
        data = signed(self.root / "signed")
        # Isolate the checks from the no-coverage case.
        data["tests"][0]["report"].update(status="passed", total=1, covered=1)
        self.view(data, 0)
        for path, value in [
            ("engines.0.files", 0),
            ("engines.0.files", 2),
            ("plan.jobs.0.files", []),
            ("plan.jobs.0.files", ["other.py"]),
            ("plan.jobs.0.rules", {}),
            ("plan.jobs.0.rules", {"F401": "warn"}),
            ("plan_sha256", "a" * 64),
            ("source.findings", [{"rule": "foo", "path": "x.py", "severity": "error"}]),
            (
                "source.findings",
                [
                    {
                        "rule": "foo",
                        "path": "x.py",
                        "severity": "error",
                        "status": "reported",
                    }
                ],
            ),
            ("tests.0.report.candidate", "0" * 40),
        ]:
            with self.subTest(field=path, value=value):
                changed = copy.deepcopy(data)
                *keys, last = path.split(".")
                cursor: Any = changed
                for key in keys:
                    cursor = cursor[int(key) if key.isdecimal() else key]
                cursor[last] = value
                self.view(changed, 2)
        data.pop("plan")
        data["base"] = ""
        self.view(data, 2)

    def test_policy(self) -> None:
        data = signed(self.root / "signed")
        plan = json.loads((self.root / "signed/plan.json").read_bytes())
        output = self.view_preview(plan)
        for item in (
            "changed",
            "ruff.toml",
            data["plan"]["runner_sha256"],
            data["plan"]["source"]["config_sha256"],
            "strict",
        ):
            self.assertIn(item, output)

    def view_preview(self, data: dict[str, Any]) -> str:
        path = self.root / "preview.json"
        path.write_text(json.dumps(data))
        result = subprocess.run(
            [CLI, "tui", path], capture_output=True, text=True, timeout=5, check=False
        )
        self.assertEqual(result.returncode, 2)
        self.assertFalse(result.stderr)
        return result.stdout

    def test_inline_controls(self) -> None:
        script = (HERE.parents[1] / "benchmarks/native/product-tree.sh").read_text()
        blocks = script.split("<<'PY'\n")[1:]
        self.assertEqual(len(blocks), 2)
        for block in blocks:
            source = block.split("\nPY\n", 1)[0]
            result = subprocess.run(
                [sys.executable, "-IO", "-c", source],
                cwd=self.root,
                capture_output=True,
                check=False,
                timeout=5,
            )
            self.assertEqual(result.returncode, 2)

    def test_optimized(self) -> None:
        for script in ("qualify", "mutations", "replay", "eslint_cases", "tui"):
            with self.subTest(script=script):
                result = subprocess.run(
                    [sys.executable, "-IO", HERE / f"{script}.py", "--help"],
                    capture_output=True,
                    check=False,
                    timeout=5,
                )
                self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
