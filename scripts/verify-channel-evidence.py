#!/usr/bin/env python3
"""Validate recorded hosted compatibility evidence before promoting a channel."""

import base64
import json
import re
import subprocess
import sys

SHA = re.compile(r"[0-9a-f]{40}\Z")
REPOSITORY = re.compile(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\Z")
SCANNER = "lhajoosten/lint-gate/.github/workflows/source-complexity.yml"
PUBLISHER = "lhajoosten/lint-gate/.github/workflows/publish-app-check.yml"
CHANNEL = "refs/heads/consumer-rehearsal-v1"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def api(path):
    result = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True)
    if path.endswith("/logs"):
        return result.stdout
    return json.loads(result.stdout)


def pinned_reference(run, path, revision, commit):
    matching = []
    for reference in run.get("referenced_workflows") or []:
        accepted_paths = {f"{path}@{revision}"}
        if revision.startswith("refs/heads/"):
            accepted_paths.add(f"{path}@{revision.removeprefix('refs/heads/')}")
        if reference.get("path") in accepted_paths and reference.get("sha") == commit:
            if revision.startswith("refs/heads/") and reference.get("ref") != revision:
                continue
            matching.append(reference)
    return len(matching) == 1


def job(api_call, repository, run_id, name):
    page = api_call(f"repos/{repository}/actions/runs/{run_id}/jobs?per_page=100")
    require(page.get("total_count", 0) <= 100, "Too many jobs to verify without pagination")
    jobs = [item for item in page.get("jobs", []) if item.get("name") == name]
    require(len(jobs) == 1 and jobs[0].get("conclusion") == "success", f"Job {name} did not succeed uniquely")
    return jobs[0]


def succeeded(job_data, name):
    return len([step for step in job_data.get("steps", []) if step.get("name") == name and step.get("conclusion") == "success"]) == 1


def scanner_run(api_call, repository, evidence, candidate, scenario, revision):
    record = evidence["scans"][scenario]
    run_id = record["run_id"]
    require(isinstance(run_id, int) and not isinstance(run_id, bool) and run_id > 0, "Invalid scan run ID")
    require(isinstance(record.get("pr"), int) and not isinstance(record["pr"], bool) and record["pr"] > 0, "Invalid pull request number")
    for name in ("head", "base", "candidate"):
        require(isinstance(record.get(name), str) and SHA.fullmatch(record[name]), f"Invalid {name} SHA")
    run = api_call(f"repos/{repository}/actions/runs/{run_id}")
    require(run.get("id") == run_id and run.get("event") == "pull_request", "Scan is not the recorded PR run")
    require(run.get("repository", {}).get("full_name") == repository, "Scan belongs to another repository")
    require(run.get("head_sha") == record["head"] and run.get("status") == "completed" and run.get("conclusion") == "success", "Scan head or outcome differs")
    expected_path = f".github/workflows/lint-gate-rehearsal-{scenario}.yml"
    require(run.get("path", "").split("@")[0] == expected_path, "Unexpected scanner caller")
    base_file = api_call(f"repos/{repository}/contents/{expected_path}?ref={record['base']}")
    candidate_file = api_call(f"repos/{repository}/contents/{expected_path}?ref={record['candidate']}")
    require(base_file.get("type") == "file" and isinstance(base_file.get("sha"), str) and base_file["sha"] == candidate_file.get("sha"), "Candidate changed its scanner caller")
    caller = base64.b64decode(base_file["content"], validate=False).decode("utf-8")
    uses = f"uses: {SCANNER}@{revision.removeprefix('refs/heads/')}"
    require(caller.count(uses) == 1, "Caller does not select the expected scanner")
    if scenario == "override":
        require("publish-report: true" in caller, "Override caller does not enable App evidence")
    require(pinned_reference(run, SCANNER, revision, candidate), "Scanner resolved a different provider commit")
    scan = job(api_call, repository, run_id, "complexity / complexity")
    marker = f"Record candidate {record['pr']} {record['candidate']} {record['base']}"
    require(any(step.get("name") == marker for step in scan.get("steps", [])), "PR coordinates differ from the run")
    require(succeeded(scan, "Record scanner provenance") and succeeded(scan, "Scan source"), "The scanner did not complete its real source scan")
    return run, record


def verify(evidence, repository, candidate, api_call=api):
    require(REPOSITORY.fullmatch(repository) is not None, "Invalid pilot repository")
    require(SHA.fullmatch(candidate) is not None, "Invalid candidate SHA")
    require(evidence.get("format_version") == 1 and evidence.get("provider_sha") == candidate, "Evidence version or provider differs")
    require(evidence.get("repository") == repository, "Evidence repository differs")
    scenarios = (("default", CHANNEL), ("override", CHANNEL), ("immutable", candidate))
    scanned = [scanner_run(api_call, repository, evidence, candidate, name, revision) for name, revision in scenarios]
    require(len({record["run_id"] for _, record in scanned}) == 3, "Each scanner scenario needs its own run")
    require(len({(record["pr"], record["head"], record["base"], record["candidate"]) for _, record in scanned}) == 1, "Scanner scenarios used different PR revisions")
    base = scanned[0][1]["base"]
    for path in (".lint-gate/policy.json", ".lint-gate/baseline.json"):
        tracked = api_call(f"repos/{repository}/contents/{path}?ref={base}")
        require(tracked.get("type") == "file" and isinstance(tracked.get("sha"), str), f"Missing pilot {path} at PR base")
        if path.endswith("policy.json"):
            policy = json.loads(base64.b64decode(tracked["content"], validate=False))
            require(policy.get("mode") == "baseline", "Pilot policy must exercise its existing baseline")
    default_job = job(api_call, repository, scanned[0][1]["run_id"], "complexity / complexity")
    require(any(step.get("name") == "Upload the App report" and step.get("conclusion") == "skipped" for step in default_job.get("steps", [])), "The default caller did not use the default report setting")
    require(scanned[1][1].get("publish_report") is True, "The override must enable report publication")
    override_job = job(api_call, repository, scanned[1][1]["run_id"], "complexity / complexity")
    require(succeeded(override_job, "Upload the App report"), "The override did not upload an App report")
    publisher = evidence["publisher"]
    run_id = publisher["run_id"]
    require(isinstance(run_id, int) and not isinstance(run_id, bool) and run_id > 0, "Invalid publisher run ID")
    run = api_call(f"repos/{repository}/actions/runs/{run_id}")
    require(run.get("id") == run_id and run.get("event") == "workflow_run" and run.get("status") == "completed" and run.get("conclusion") == "success", "Publisher did not complete successfully")
    require(run.get("repository", {}).get("full_name") == repository, "Publisher belongs to another repository")
    require(pinned_reference(run, PUBLISHER, CHANNEL, candidate), "Publisher resolved a different provider commit")
    scan_job = job(api_call, repository, run_id, "advisory / scan")
    require(succeeded(scan_job, "Record verified scanner provenance") and succeeded(scan_job, "Independently scan the verified PR merge tree"), "Publisher did not independently verify and rescan")
    logs = api_call(f"repos/{repository}/actions/jobs/{scan_job['id']}/logs")
    expected_source = f"Verified source run: {scanned[1][1]['run_id']} attempt {scanned[1][0]['run_attempt']}"
    require(any(line.endswith(expected_source) for line in logs.splitlines()), "Publisher verified a different source run")
    advisory = job(api_call, repository, run_id, "advisory / advisory")
    require(succeeded(advisory, "Publish the advisory check"), "Publisher did not run its advisory entry point")
    require(publisher.get("source_run_id") == scanned[1][1]["run_id"], "Publisher evidence does not name the override source run")
    app_id = publisher.get("app_id")
    require(isinstance(app_id, int) and not isinstance(app_id, bool) and app_id > 0, "Invalid App ID")
    source_run, source = scanned[1]
    checks = api_call(f"repos/{repository}/commits/{source['head']}/check-runs?check_name=Lint+Gate+%28advisory%29&app_id={app_id}&filter=all&per_page=100")
    require(checks.get("total_count", 0) <= 100, "Too many advisory checks to verify")
    expected_external_id = f"lint-gate-advisory-v1:{source_run['repository']['id']}:{source['head']}:{source_run['run_number']}:{source_run['run_attempt']}:{source['run_id']}"
    matching = [check for check in checks.get("check_runs", []) if check.get("external_id") == expected_external_id and check.get("head_sha") == source["head"] and check.get("app", {}).get("id") == app_id and check.get("status") == "completed" and check.get("conclusion") == "success"]
    require(len(matching) == 1, "No matching advisory check for the override source run")
    print(json.dumps({"provider_sha": candidate, "repository": repository, "scans": evidence["scans"], "publisher": publisher}, sort_keys=True))


def main():
    if len(sys.argv) != 4:
        raise SystemExit("usage: verify-channel-evidence.py EVIDENCE REPOSITORY PROVIDER_SHA")
    with open(sys.argv[1], encoding="utf-8") as source:
        evidence = json.load(source)
    try:
        verify(evidence, sys.argv[2], sys.argv[3])
    except (KeyError, TypeError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"Compatibility evidence rejected: {error}") from error


if __name__ == "__main__":
    main()
