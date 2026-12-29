"""Exercise the unsigned worker without provider access or a signing key."""

import hashlib
import json
import os
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "collect-native.py"
PRODUCER = runpy.run_path(str(SCRIPT))
type Object = dict[str, Any]


def settings(engine: str, config: str) -> Object:
    return {
        "id": "pinned",
        "engine": engine,
        "config": config,
        "config_sha256": hashlib.sha256(config.encode()).hexdigest(),
        "files": ["pkg/__init__.py"],
        "type_aware": False,
    }


class Collector(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        self.env = {"PATH": os.environ["PATH"], "HOME": temp.name, "NO_COLOR": "1"}

    def test_unsafe_input_paths(self) -> None:
        safe = PRODUCER["safe_path"]
        self.assertTrue(safe("shared/types/[test].py"))
        for path in [
            "",
            "/",
            "../other",
            "x/./z",
            "x/.git/config",
            ".venv/lib",
            "node_modules/a",
            "a//b",
            "--fix",
            "a:b",
            "a\\b",
            "p\nq",
        ]:
            with self.subTest(path=path):
                self.assertFalse(safe(path))
                job = settings("ruff", "")
                job["files"] = [path]
                with self.assertRaisesRegex(ValueError, "unsafe engine path"):
                    PRODUCER["invocation"](job, self.directory)

    def test_git_export_uses_only_complete_regular_blobs_from_the_selected_tree(
        self,
    ) -> None:
        repo = self.directory / "fixture"
        dest = self.directory / "isolated"
        repo.mkdir()

        def git(*args: str) -> str:
            return subprocess.check_output(
                ["git", "-c", "core.hooksPath=/dev/null", *args], cwd=repo, text=True
            ).strip()

        git("init", "--quiet")
        cargo = repo / ".cargo"
        cargo.mkdir()
        (cargo / "config.toml").write_text("[alias]\na='unused'\n")
        source = repo / "input.txt"
        source.write_bytes(b"selected\0blob")
        git("add", "-f", ".cargo/config.toml", "input.txt")
        tree = git("write-tree")
        source.write_text("changed after staging")
        export = PRODUCER["export"]
        export(repo, tree, dest, cargo=True)
        self.assertEqual((dest / "input.txt").read_bytes(), b"selected\0blob")
        self.assertFalse((dest / ".cargo").exists())
        with self.assertRaisesRegex(ValueError, "invalid revision"):
            export(repo, "HEAD", dest)
        (repo / "linked").symlink_to("input.txt")
        git("add", "linked")
        with self.assertRaisesRegex(ValueError, "unsupported Git entry"):
            export(repo, git("write-tree"), self.directory / "link-export")
        listing = subprocess.check_output(["git", "ls-tree", "-rz", tree], cwd=repo)
        for incomplete in (listing[:-1], listing + b"\0"):
            with (
                patch.object(subprocess, "check_output", return_value=incomplete),
                self.assertRaisesRegex(ValueError, "Git inventory"),
            ):
                export(repo, tree, dest)

    def test_cargo_settings(self) -> None:
        read = PRODUCER["cargo_config"]
        self.assertTrue(read("rs/.cargo/config.toml", b"[alias]\nx='unused'\n"))
        self.assertFalse(read("config.toml", b"ignored"))
        for content in [b"alias='bad'", b"[build]\njobs=1", b"[alias]\n[env]\n"]:
            with self.assertRaises(ValueError):
                read(".cargo/config", content)

    def test_missing_engine_and_wrong_real_tool_version(self) -> None:
        bad = settings("ruff", "")
        bad["version"] = "0.0.0"
        verify = PRODUCER["verify"]
        with self.assertRaises(FileNotFoundError):
            verify(bad, self.directory, {"PATH": str(self.directory)})
        with self.assertRaisesRegex(ValueError, "identity mismatch"):
            verify(bad, self.directory, self.env)
        bad["version"] = "0.17.7"
        verify(bad, self.directory, self.env)

    def test_actual_type_backend_must_match_the_reviewed_build(self) -> None:
        typed = settings("oxlint", "{}")
        typed.update(version="1.98.0", type_aware=True, tsrs_version="unreviewed")
        with self.assertRaisesRegex(ValueError, "tsrs identity mismatch"):
            PRODUCER["verify"](typed, self.directory, self.env)

    def test_timeout_unexpected_stderr_and_bounded_streams(self) -> None:
        invoke = PRODUCER["invoke"]
        with self.assertRaises(TimeoutError):
            invoke(["sleep", "2"], self.directory, self.env, 0.01)
        with self.assertRaisesRegex(ValueError, "unexpected stderr"):
            invoke(
                [sys.executable, "-I", "-c", "import sys; sys.stderr.write('noise')"],
                self.directory,
                self.env,
                30,
            )
        for fd in ("stdout", "stderr"):
            with self.assertRaisesRegex(ValueError, "output over budget"):
                invoke(
                    [
                        sys.executable,
                        "-I",
                        "-c",
                        f"import sys; sys.{fd}.write('x' * 8388609)",
                    ],
                    self.directory,
                    self.env,
                    30,
                )
        with self.assertRaises(UnicodeDecodeError):
            invoke(
                [sys.executable, "-I", "-c", "import os; os.write(1,bytes([255]))"],
                self.directory,
                self.env,
                30,
            )

    def test_clippy_failure_summaries(self) -> None:
        check = PRODUCER["expected_stderr"]
        args = ["cargo", "clippy"]
        valid = (
            b"error: could not compile \x60sample\x60 (lib) due to 1 previous error\n"
        )
        self.assertTrue(check(args, 101, valid))
        self.assertTrue(
            check(
                args,
                101,
                valid + b"warning: build failed, waiting for other jobs to finish...\n",
            )
        )
        for command, code, error in [
            (args, 0, valid),
            (["other"], 101, valid),
            (args, 101, b"tool failed\n"),
            (args, 101, valid + b"trailing\n"),
        ]:
            self.assertFalse(check(command, code, error))

    def test_configuration_bytes_and_unknown_engines(self) -> None:
        job = settings("ruff", "")
        job["config"] = "untrusted"
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            PRODUCER["invocation"](job, self.directory)
        with self.assertRaisesRegex(ValueError, "unapproved engine"):
            PRODUCER["invocation"](settings("unknown", ""), self.directory)
        project = settings("ty", "[tool.ty]\n")
        project["config_path"] = "pyproject.toml"
        with self.assertRaisesRegex(ValueError, "disposable workspace"):
            PRODUCER["invocation"](project, self.directory)
        cwd = self.directory / "root"
        cwd.mkdir()
        (cwd / "ty.toml").write_text("")
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            PRODUCER["invocation"](project, self.directory, cwd)

    def test_oxlint_overrides_are_rooted_and_external_plugins_are_rejected(
        self,
    ) -> None:
        call = PRODUCER["invocation"]
        root = self.directory / "web"
        root.mkdir()
        candidate = root / ".oxlintrc.json"
        candidate.write_text("candidate")
        text = '{"overrides":[{"files":["src/lib/**"],"rules":{"eqeqeq":"error"}}]}'
        job = settings("oxlint", text)
        with self.assertRaisesRegex(ValueError, "disposable"):
            call(job, self.directory)
        command = call(job, self.directory, root)
        config = Path(command[command.index("--config") + 1])
        self.assertEqual(config.parent, root)
        self.assertEqual(config.read_bytes(), text.encode())
        self.assertEqual(candidate.read_text(), "candidate")
        for unsafe in [
            [],
            {"extends": ["./untrusted"]},
            {"jsPlugins": ["./untrusted.mjs"]},
            {"overrides": {}},
            {"overrides": [{"jsPlugins": ["./untrusted.mjs"]}]},
            {"overrides": [False]},
        ]:
            with self.subTest(unsafe=unsafe), self.assertRaises(ValueError):
                call(settings("oxlint", json.dumps(unsafe)), self.directory, root)

    def test_eslint_arguments_use_only_the_protected_config(self) -> None:
        job = settings("eslint", "export default [];\n")
        job["files"] = ["src/pages/app.tsx"]
        command = PRODUCER["invocation"](job, self.directory)
        self.assertEqual(
            command,
            [
                "eslint",
                "--no-config-lookup",
                "--no-ignore",
                "--no-inline-config",
                "--config",
                str(self.directory / "config.mjs"),
                "--format",
                "json",
                "--",
                "src/pages/app.tsx",
            ],
        )
        self.assertEqual((self.directory / "config.mjs").read_text(), job["config"])

    def test_contract_plugins_and_unreviewed_settings(self) -> None:
        valid = """[tool.importlinter]
root_package="pkg"
[[tool.importlinter.contracts]]
name="Layer check"
id="layers"
type="layers"
layers=["pkg.api","pkg.data"]
"""
        job = settings("import-linter", valid)
        job["rules"] = {"layers": "error"}
        validate = PRODUCER["native_contracts"]
        validate(job)
        for text in [
            valid.replace('type="layers"', 'type="custom.module"'),
            valid.replace('id="layers"', 'id="unexpected"'),
            valid.replace('root_package="pkg"', 'root_package="foreign"'),
            valid.replace("root_package", "extra_setting=true\nroot_package"),
            valid + "ignore_imports=[]\n",
        ]:
            with self.assertRaises(ValueError):
                validate({**job, "config": text})

    def test_suite_files_are_bounded_and_regular(self) -> None:
        read = PRODUCER["test_results"]
        plan = {"tests": {"coverage": "a"}}
        with self.assertRaisesRegex(ValueError, "missing"):
            read(plan, None)
        file = self.directory / "coverage.info"
        file.symlink_to(self.directory / "missing")
        with self.assertRaisesRegex(ValueError, "invalid"):
            read(plan, self.directory)
        file.unlink()
        with file.open("wb") as stream:
            stream.truncate(8388609)
        with self.assertRaisesRegex(ValueError, "invalid"):
            read(plan, self.directory)
        file.write_text("test-only\n")
        self.assertEqual(
            read(plan, self.directory),
            [{"suite": "coverage", "policy_sha256": "a", "evidence": "test-only\n"}],
        )

    def test_cli_rejects_modified_plans_before_running_a_tool(self) -> None:
        path = self.directory / "plan.json"
        path.write_text(
            json.dumps(
                {
                    "status": "preview",
                    "plan_sha256": "0" * 64,
                    "plan": {"schema": 1, "jobs": [{"engine": "unreviewed"}]},
                }
            )
        )
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPT),
                "--plan",
                str(path),
                "--repo",
                str(self.directory),
                "--runner-sha256",
                "1" * 64,
            ],
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, b"")
        self.assertIn(b"plan digest mismatch", result.stderr)


if __name__ == "__main__":
    unittest.main()
