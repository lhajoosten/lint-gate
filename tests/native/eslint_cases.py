"""Run with the locked ESLint tools on PATH and TMPDIR under their package root."""

import argparse
import runpy
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name("qualify.py")))
write = helpers["write"]
commit = helpers["commit"]

CONFIG = """
import parser from '@typescript-eslint/parser';
import react from 'eslint-plugin-react-hooks';

if not __debug__:
    raise SystemExit(2)
export default [{
  files: ['**/*.ts', '**/*.tsx'],
  languageOptions: { parser },
  plugins: {'react-hooks': react},
  rules: {'react-hooks/rules-of-hooks': 'error', 'no-debugger': 'warn'}
}];
"""


def exercise(cli: Path, work: Path) -> None:
    public, runtime = helpers["signing_fixture"](work)
    repo = work / "repo"
    repo.mkdir()
    helpers["git"](repo, "init", "-q")
    write(
        repo, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    hook = "react-hooks/rules-of-hooks"
    job = helpers["job"]("eslint", "web", [hook, "no-debugger"], "legacy.mjs")
    job["rules"][1]["severity"] = "warn"
    write(
        repo,
        ".lint-gate/check.json",
        {"schema": 1, "runner_sha256": runtime, "public_key": public, "engines": [job]},
    )
    write(repo, "legacy.mjs", CONFIG)
    write(repo, "web/index.ts", "export const version: number = 1;\n")
    file = "web/App.tsx"
    write(repo, file, "export function App() { return <div/>; }\n")
    base = commit(repo, "approved")
    for label, code, status in [
        ("passing", "", 0),
        ("warning", "'😄'; debugger;", 0),
        (
            "blocked",
            "/* eslint-disable */\nexport function App() { if (x) useState(); return <div/>; }",
            1,
        ),
        ("parse", "export const value: = 3;", 2),
    ]:
        if code:
            write(repo, "legacy.mjs", "throw new Error('untrusted config');")
            write(repo, file, code + "\n")
        head = commit(repo, label) if code else base
        report = helpers["check"](
            cli, repo, base, head, work, runtime, one=True, expected=status
        )
        [engine] = report["engines"]
        assert engine["files"] == 2
        if label == "warning":
            [warning] = report["findings"]
            assert warning["rule"] == "no-debugger" and warning["start"]["column"] == 9
        if status == 1:
            assert report["findings"][0]["rule"] == hook
        if status == 2:
            [issue] = engine["issues"]
            assert issue["rule"] == "eslint/parser-error" and issue["path"] == file
            assert issue["start"] == {"line": 1, "column": 20}
        helpers["preserve"](work, label)


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--cli", type=Path, required=True)
    args.add_argument("--work", type=Path, required=True)
    opts = args.parse_args()
    exercise(opts.cli.resolve(), opts.work.resolve())
