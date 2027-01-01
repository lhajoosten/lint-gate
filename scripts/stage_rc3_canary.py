#!/usr/bin/env python3
"""Stage bounded scanner output with trusted workflow-run coordinates."""

import hashlib
import json
import os
import re
import shutil
from pathlib import Path


def main():
    stage = Path(os.environ["STAGE_DIR"])
    stage.mkdir(parents=True, exist_ok=True)
    native = os.environ.get("NATIVE_EXIT", "")
    if not native.isdecimal() or int(native) > 255:
        native = None
    report = None
    output_file = Path(os.environ["OUTPUT_FILE"])
    if native is not None and output_file.is_file():
        reports = re.findall(r"^report=(/out/[A-Za-z0-9._-]+\.json)$", output_file.read_text(), re.M)
        if len(reports) == 1:
            source = Path(os.environ["OUTPUT_FILE"]).parent / Path(reports[0]).name
            if source.is_file() and source.stat().st_size <= 262144:
                raw = source.read_bytes()
                try:
                    parsed = json.loads(raw)
                except (ValueError, UnicodeDecodeError):
                    parsed = None
                if isinstance(parsed, dict):
                    report = raw
    manifest = {
        "version": 1,
        "repository_id": 1520723089,
        "pull_request": int(os.environ["PR_NUMBER"]),
        "head": os.environ["HEAD_SHA"],
        "base": os.environ["BASE_SHA"],
        "source_run": int(os.environ["SOURCE_RUN"]),
        "source_conclusion": os.environ.get("SOURCE_CONCLUSION", ""),
        "expected": os.environ["EXPECTED_OUTCOME"],
        "image": "docker.io/lhajoosten/lint-gate@sha256:67e579f7a84d9bbe2c56f56a6e9523efcbed70b6005813d6d489c28bd1d16635",
        "native_exit": None if native is None else int(native),
        "report_sha256": None,
    }
    if report is not None:
        (stage / "report.json").write_bytes(report)
        manifest["report_sha256"] = hashlib.sha256(report).hexdigest()
    (stage / "manifest.json").write_text(json.dumps(manifest, sort_keys=True), encoding="utf-8")
    artifact = f"lint-gate-rc3-result-{os.environ['GITHUB_RUN_ID']}-{os.environ['GITHUB_RUN_ATTEMPT']}"
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"artifact_name={artifact}\nartifact_ready=true\n")


if __name__ == "__main__":
    main()
