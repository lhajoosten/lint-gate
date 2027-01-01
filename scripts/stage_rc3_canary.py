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
    provenance_verified = os.environ.get("PROVENANCE_VERIFIED") == "true"
    provenance = None
    if provenance_verified:
        try:
            provenance = json.loads(Path(os.environ["PROVENANCE_FILE"]).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            raise ValueError("Verified provenance artifact is missing or invalid") from None
        if (
            provenance.get("schema") != 1
            or provenance.get("repository_id") != 1520723089
            or provenance.get("pr") != int(os.environ["PR_NUMBER"])
            or provenance.get("head_sha") != os.environ["HEAD_SHA"]
            or provenance.get("base_sha") != os.environ["BASE_SHA"]
            or provenance.get("run_id") != int(os.environ["SOURCE_RUN"])
            or provenance.get("run_attempt") != int(os.environ["SOURCE_RUN_ATTEMPT"])
            or not isinstance(provenance.get("workflow_sha"), str)
            or not re.fullmatch(r"[0-9a-f]{40}", provenance["workflow_sha"])
        ):
            raise ValueError("Provenance artifact does not match the verified native PR/run")
    manifest = {
        "version": 1,
        "provenance_verified": provenance_verified,
        "provenance": provenance,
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
