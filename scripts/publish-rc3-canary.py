#!/usr/bin/env python3
"""Publish one exact RC3 canary run as the installed Lint Gate App."""

import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


REPOSITORY = "lhajoosten/lint-gate-rc3-private-canary"
REPOSITORY_ID = 1520723089
APP_ID = 5874043
BOT_ID = 359848345
BOT_LOGIN = "lint-gate[bot]"
CHECK_NAME = "Lint Gate (advisory)"
REQUIRED_CHECK_NAME = "Lint Gate (required)"
IMAGE = "docker.io/lhajoosten/lint-gate@sha256:67e579f7a84d9bbe2c56f56a6e9523efcbed70b6005813d6d489c28bd1d16635"


class PublishError(RuntimeError):
    pass


def api(path, method="GET", body=None):
    request = urllib.request.Request(
        "https://api.github.com" + path,
        data=None if body is None else json.dumps(body).encode(),
        method=method,
        headers={
            "Authorization": "Bearer " + os.environ["GH_TOKEN"],
            "Accept": "application/vnd.github+json",
            "Content-Type": "application/json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        raise PublishError(f"GitHub API {method} {path} returned HTTP {error.code}") from None


def env_positive(name):
    value = os.environ[name]
    if not value.isascii() or not value.isdecimal() or int(value) < 1:
        raise PublishError(f"Invalid {name}")
    return int(value)


def comments_for_pr(call, number):
    comments = []
    for page in range(1, 21):
        items = call(f"/repos/{REPOSITORY}/issues/{number}/comments?per_page=100&page={page}")
        if not isinstance(items, list):
            raise PublishError("The App token could not read PR comments")
        comments.extend(items)
        if len(items) < 100:
            return comments
    raise PublishError("Comment pagination limit reached; refusing to guess whether a marker exists")


def validate_source_run(call, number, expected_head, source_run):
    repo = call(f"/repos/{REPOSITORY}")
    if repo.get("id") != REPOSITORY_ID or repo.get("private") is not False or repo.get("full_name") != REPOSITORY:
        raise PublishError("The configured canary repository identity changed")
    workflow = call(f"/repos/{REPOSITORY}/actions/workflows/rc3-qualification.yml")
    run = call(f"/repos/{REPOSITORY}/actions/runs/{source_run}")
    if (
        workflow.get("id") != 476885548
        or run.get("id") != source_run
        or run.get("repository", {}).get("id") != REPOSITORY_ID
        or run.get("workflow_id") != workflow.get("id")
        or run.get("event") != "pull_request_target"
        or run.get("status") != "completed"
        or not isinstance(run.get("run_number"), int)
        or run.get("run_number") < 1
        or not isinstance(run.get("run_attempt"), int)
        or run.get("run_attempt") < 1
    ):
        raise PublishError("The source run is not a completed RC3 canary workflow run")
    exact = any(
        item.get("number") == number and item.get("head", {}).get("sha") == expected_head
        for item in run.get("pull_requests", [])
    )
    return run, exact


def latest_source_run(call, workflow_id, number, expected_head):
    """Return the newest native qualification run associated with this exact PR head."""
    matches = []
    for page in range(1, 21):
        result = call(
            f"/repos/{REPOSITORY}/actions/workflows/{workflow_id}/runs"
            f"?event=pull_request_target&per_page=100&page={page}"
        )
        items = result.get("workflow_runs")
        if not isinstance(items, list):
            raise PublishError("The App token could not read qualification run ordering")
        for item in items:
            if (
                item.get("workflow_id") == workflow_id
                and item.get("event") == "pull_request_target"
                and item.get("head_sha") == expected_head
            ):
                if (
                    not isinstance(item.get("id"), int)
                    or not isinstance(item.get("run_number"), int)
                    or item.get("run_number") < 1
                    or not isinstance(item.get("run_attempt"), int)
                    or item.get("run_attempt") < 1
                ):
                    raise PublishError("A matching qualification run lacks native ordering metadata")
                matches.append(item)
        if len(items) < 100:
            return max(matches, key=lambda item: (item["run_number"], item["run_attempt"])) if matches else None
    raise PublishError("Qualification run pagination limit reached; refusing to guess which run is current")

def load_verified_scan(directory, number, head, base, source_run, expected, run_attempt):
    manifest_path = Path(directory) / "manifest.json"
    report_path = Path(directory) / "report.json"
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if any(
        manifest.get(key) != value
        for key, value in {
            "version": 1,
            "repository_id": REPOSITORY_ID,
            "pull_request": number,
            "head": head,
            "base": base,
            "source_run": source_run,
            "source_conclusion": "success",
            "expected": expected,
            "image": IMAGE,
        }.items()
    ):
        return None
    provenance_verified = manifest.get("provenance_verified") is True
    provenance = manifest.get("provenance")
    if provenance_verified:
        if (
            not isinstance(provenance, dict)
            or provenance.get("schema") != 1
            or provenance.get("repository_id") != REPOSITORY_ID
            or provenance.get("pr") != number
            or provenance.get("head_sha") != head
            or provenance.get("base_sha") != base
            or provenance.get("run_id") != source_run
            or provenance.get("run_attempt") != run_attempt
            or not isinstance(provenance.get("workflow_sha"), str)
            or len(provenance["workflow_sha"]) != 40
            or any(c not in "0123456789abcdef" for c in provenance["workflow_sha"])
        ):
            return None
    native_exit = manifest.get("native_exit")
    digest = manifest.get("report_sha256")
    if native_exit not in (0, 1) or not isinstance(digest, str) or len(digest) != 64:
        return None
    try:
        raw = report_path.read_bytes()
        if len(raw) > 262144 or hashlib.sha256(raw).hexdigest() != digest:
            return None
        report = json.loads(raw)
    except (OSError, ValueError):
        return None
    comparison = report.get("comparison") or {}
    findings = report.get("findings")
    diagnostics = report.get("diagnostics")
    initial = (number, base, head) == (
        2, "50720f2574f1dff01f50c845b71e40a8bac17260", "c74ea6651febfdc4dccc8bc0d16a968e50084ffc"
    )
    if initial:
        if (report.get("mode") != "strict" or report.get("files_scanned") != 1
                or comparison or findings != [] or diagnostics != [] or native_exit != 0):
            return None
    elif (
        comparison.get("status") != "complete"
        or comparison.get("base_diagnostics") != []
        or comparison.get("base_revision") != base
        or comparison.get("candidate_revision") != head
        or not isinstance(findings, list)
        or not isinstance(diagnostics, list)
        or diagnostics
    ):
        return None
    blocking = sum(1 for item in findings if isinstance(item, dict) and item.get("status") == "blocking")
    reported = sum(1 for item in findings if isinstance(item, dict) and item.get("status") == "reported")
    baselined = sum(1 for item in findings if isinstance(item, dict) and item.get("status") == "baselined")
    if bool(blocking) != (native_exit == 1):
        return None
    return {
        "initial": initial,
        "outcome": "blocking" if native_exit == 1 else "passed",
        "provenance_verified": provenance_verified,
        "blocking": blocking,
        "reported": reported,
        "baselined": baselined,
    }


def check_records(call, head, external_id, check_name=CHECK_NAME):
    path = (
        f"/repos/{REPOSITORY}/commits/{head}/check-runs?check_name="
        + urllib.parse.quote(check_name)
        + f"&app_id={APP_ID}&filter=all&per_page=100"
    )
    result = call(path)
    records = result.get("check_runs")
    if not isinstance(records, list):
        raise PublishError("The App token could not read check runs")
    if result.get("total_count", len(records)) > len(records):
        raise PublishError("Check-run pagination is incomplete; refusing to guess whether a marker exists")
    matches = [item for item in records if item.get("external_id") == external_id]
    if len(matches) > 1:
        raise PublishError("Duplicate App check records exist for this exact run")
    if matches and matches[0].get("app", {}).get("id") != APP_ID:
        raise PublishError("The exact check marker belongs to another App")
    return matches


def publish(env, call=api):
    number = int(env_positive_from(env, "PR_NUMBER"))
    source_run = int(env_positive_from(env, "SOURCE_RUN"))
    expected_head = env["EXPECTED_HEAD"]
    expected = env["EXPECTED_OUTCOME"]
    if len(expected_head) != 40 or any(c not in "0123456789abcdef" for c in expected_head):
        raise PublishError("Invalid expected head SHA")
    if expected not in {"passed", "blocking", "automated"}:
        raise PublishError("Invalid expected scenario result")

    run, associated = validate_source_run(call, number, expected_head, source_run)
    latest = latest_source_run(call, run["workflow_id"], number, expected_head)
    is_latest = (
        latest is not None
        and latest.get("id") == source_run
        and latest.get("run_attempt") == run.get("run_attempt")
    )
    pr = call(f"/repos/{REPOSITORY}/pulls/{number}")
    if pr.get("head", {}).get("repo", {}).get("id") != REPOSITORY_ID or pr.get("number") != number or pr.get("base", {}).get("ref") != "main":
        raise PublishError("The requested PR is not the configured canary PR")
    observed_head = pr.get("head", {}).get("sha")
    observed_base = pr.get("base", {}).get("sha")
    if not observed_head or not observed_base:
        raise PublishError("GitHub did not return current PR coordinates")
    stale = (
        observed_head != expected_head
        or pr.get("state") != "open"
        or pr.get("base", {}).get("ref") != "main"
    )
    source_conclusion = run.get("conclusion")
    scan = None
    if not stale and is_latest and source_conclusion == "success":
        scan = load_verified_scan(
            env.get("ARTIFACT_DIR", ""),
            number,
            expected_head,
            observed_base,
            source_run,
            expected,
            run.get("run_attempt"),
        )
        associated = associated or bool(scan and scan.get("provenance_verified"))
    if stale:
        outcome = "superseded"
    elif not is_latest:
        outcome = "superseded"
    elif not associated:
        outcome = "incomplete"
    elif source_conclusion == "cancelled":
        outcome = "cancelled"
    elif source_conclusion == "failure":
        outcome = "failed"
    elif source_conclusion != "success":
        outcome = "incomplete"
    else:
        outcome = scan["outcome"] if scan else "incomplete"
    marker = f"<!-- lint-gate-feedback:v1:{number}:{expected_head}:{source_run} -->"
    external_id = f"lint-gate-rc3-canary:{number}:{expected_head}:{source_run}"
    count_text = (
        f"Blocking: {scan['blocking']}; reported: {scan['reported']}; baselined: {scan['baselined']}."
        if scan else "No trusted complete RC3 report was available for this exact head."
    )
    if scan and scan.get("initial"):
        count_text = "Initial strict full scan of the first Rust fixture. No base comparison. " + count_text
    association_text = "" if associated else " GitHub did not provide exact PR/head run association evidence."
    status_text = {
        "passed": "passed",
        "blocking": "blocking",
        "incomplete": "incomplete",
        "cancelled": "cancelled before scanning",
        "failed": "source qualification failed",
        "superseded": "superseded before publication; this result is not current",
    }[outcome]
    run_url = run.get("html_url", "")
    if not run_url.startswith(f"https://github.com/{REPOSITORY}/actions/runs/{source_run}"):
        raise PublishError("The source run URL did not verify against the fixed canary")
    terminal_detail = (
        f"The completed qualification run concluded `{source_conclusion}`; RC3 scanning was skipped."
        if outcome in {"cancelled", "failed", "incomplete"} and source_conclusion and source_conclusion != "success"
        else ""
    )
    summary = (
        f"Expected scenario: **{expected}**. Actual RC3 outcome: **{status_text}**.\n\n"
        f"{count_text}{association_text}\n\n{terminal_detail}\n\n"
        f"Image: `{IMAGE}`.\n\n"
        f"Source canary run: {run_url}\n\n"
        f"Scanned head: `{expected_head}`; base: `{observed_base}`."
    )
    conclusion = {
        "passed": "success",
        "blocking": "failure",
        "failed": "failure",
        "cancelled": "neutral",
        "incomplete": "neutral",
        "superseded": "neutral",
    }[outcome]
    details_url = f"https://github.com/{REPOSITORY}/pull/{number}"
    check_body = {
        "name": CHECK_NAME,
        "head_sha": expected_head,
        "external_id": external_id,
        "details_url": details_url,
        "status": "completed",
        "conclusion": conclusion,
        "output": {"title": f"Lint Gate RC3 outcome: {outcome}", "summary": summary},
    }

    # Preflight both surfaces and reject duplicate or foreign markers before any write.
    check_matches = check_records(call, expected_head, external_id, CHECK_NAME)
    comments = comments_for_pr(call, number)
    marked = [item for item in comments if marker in item.get("body", "")]
    if len(marked) > 1:
        raise PublishError("Duplicate PR comment markers exist for this exact run")
    if marked and (
        marked[0].get("user", {}).get("id") != BOT_ID
        or marked[0].get("user", {}).get("login") != BOT_LOGIN
    ):
        raise PublishError("The exact PR comment marker belongs to another actor")

    current = call(f"/repos/{REPOSITORY}/pulls/{number}")
    before_head, before_base = current.get("head", {}).get("sha"), current.get("base", {}).get("sha")
    if (before_head, before_base) != (observed_head, observed_base):
        raise PublishError("The PR moved during preflight; rerun against the current head")

    if check_matches:
        check_id = check_matches[0]["id"]
        written_check = call(f"/repos/{REPOSITORY}/check-runs/{check_id}", "PATCH", check_body)
    else:
        written_check = call(f"/repos/{REPOSITORY}/check-runs", "POST", check_body)
    if written_check.get("app", {}).get("id") != APP_ID:
        raise PublishError("The native check response was not attributed to the Lint Gate App")
    check_readback = check_records(call, expected_head, external_id)
    if len(check_readback) != 1 or check_readback[0].get("id") != written_check.get("id"):
        raise PublishError("The native App check readback did not match the write")

    current = call(f"/repos/{REPOSITORY}/pulls/{number}")
    current_head, current_base = current.get("head", {}).get("sha"), current.get("base", {}).get("sha")
    if (current_head, current_base) != (before_head, before_base):
        outcome = "superseded"
        summary = (
            f"Expected scenario: **{expected}**. Actual RC3 outcome: **superseded during publication**.\n\n"
            f"The PR moved from `{before_head}` to `{current_head}` while publishing. The check applies only to the scanned head."
        )
        check_body["conclusion"] = "neutral"
        check_body["output"] = {"title": "Lint Gate RC3 outcome: superseded", "summary": summary}
        written_check = call(f"/repos/{REPOSITORY}/check-runs/{written_check['id']}", "PATCH", check_body)

    comment_body = marker + "\n" + summary
    if marked:
        written_comment = call(
            f"/repos/{REPOSITORY}/issues/comments/{marked[0]['id']}", "PATCH", {"body": comment_body}
        )
    else:
        written_comment = call(
            f"/repos/{REPOSITORY}/issues/{number}/comments", "POST", {"body": comment_body}
        )
    actor = written_comment.get("user", {})
    if actor.get("id") != BOT_ID or actor.get("login") != BOT_LOGIN or actor.get("type") != "Bot":
        raise PublishError("The PR feedback response was not attributed to lint-gate[bot]")
    comment_readback = call(f"/repos/{REPOSITORY}/issues/comments/{written_comment['id']}")
    actor = comment_readback.get("user", {})
    if marker not in comment_readback.get("body", "") or actor.get("id") != BOT_ID:
        raise PublishError("The native PR comment readback did not match the write")
    post_comments = comments_for_pr(call, number)
    post_marked = [item for item in post_comments if marker in item.get("body", "")]
    if len(post_marked) != 1 or post_marked[0].get("id") != written_comment.get("id"):
        raise PublishError("The native PR comment readback found duplicate or mismatched markers")
    final_pr = call(f"/repos/{REPOSITORY}/pulls/{number}")
    if (final_pr.get("head", {}).get("sha"), final_pr.get("base", {}).get("sha")) != (current_head, current_base):
        raise PublishError("The PR moved again during publication; result is bound to the recorded old head")

    # Keep the branch-protection gate separate from per-run advisory feedback.
    # Only an exact, current-head, complete scanner pass can be green.
    required_published = False
    if is_latest and not stale and current_head == expected_head:
        final_latest = latest_source_run(call, run["workflow_id"], number, expected_head)
        if (
            final_latest is not None
            and final_latest.get("id") == source_run
            and final_latest.get("run_attempt") == run.get("run_attempt")
        ):
            required_external_id = f"lint-gate-rc3-required:{number}:{expected_head}"
            required_matches = check_records(
                call, expected_head, required_external_id, REQUIRED_CHECK_NAME
            )
            required_pass = (
                outcome == "passed"
                and source_conclusion == "success"
                and associated
                and scan is not None
            )
            required_conclusion = "success" if required_pass else "failure"
            provenance = f"<!-- lint-gate-source-run:{source_run}:{run['run_number']} -->"
            required_body = {
                "name": REQUIRED_CHECK_NAME,
                "head_sha": expected_head,
                "external_id": required_external_id,
                "details_url": details_url,
                "status": "completed",
                "conclusion": required_conclusion,
                "output": {
                    "title": "Lint Gate required RC3 check: " + ("passed" if required_pass else "blocked"),
                    "summary": (
                        f"{provenance}\n"
                        f"Only a complete, verified RC3 pass for the current PR head can satisfy this gate. "
                        f"Advisory outcome: `{outcome}`; source run: {run_url}."
                    ),
                },
            }
            if required_matches:
                required_id = required_matches[0]["id"]
                written_required = call(
                    f"/repos/{REPOSITORY}/check-runs/{required_id}", "PATCH", required_body
                )
            else:
                written_required = call(
                    f"/repos/{REPOSITORY}/check-runs", "POST", required_body
                )
            if written_required.get("app", {}).get("id") != APP_ID:
                raise PublishError("The required gate response was not attributed to the Lint Gate App")
            # The list endpoint can briefly return the previous result after a write.
            # Retry only reads and require the same App, object, head and verdict.
            for delay in (0, 1, 2, 4):
                if delay:
                    time.sleep(delay)
                readback = check_records(call, expected_head, required_external_id, REQUIRED_CHECK_NAME)
                if (
                    len(readback) == 1
                    and readback[0].get("id") == written_required.get("id")
                    and readback[0].get("head_sha") == expected_head
                    and readback[0].get("conclusion") == required_conclusion
                    and readback[0].get("app", {}).get("id") == APP_ID
                ):
                    break
            else:
                raise PublishError("The required App gate readback did not match its fail-closed write")
            required_published = True

    print(
        f"Published {outcome} to PR #{number} for scanned head {expected_head}; "
        f"advisory App feedback read back; required gate {'updated' if required_published else 'left unchanged'}."
    )
    return outcome == expected if expected in {"passed", "blocking"} else outcome == "passed"


def env_positive_from(env, name):
    value = env[name]
    if not value.isascii() or not value.isdecimal() or int(value) < 1:
        raise PublishError(f"Invalid {name}")
    return value


def main():
    return 0 if publish(os.environ) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (KeyError, OSError, ValueError, PublishError) as error:
        print(f"::error::{error}", file=sys.stderr)
        sys.exit(1)
