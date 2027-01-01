import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).parents[1] / "scripts" / "publish-rc3-canary.py"
spec = importlib.util.spec_from_file_location("publisher", SCRIPT)
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)


HEAD = "a" * 40
BASE = "b" * 40
RUN = 6789
NUMBER = 12
MARKER = f"<!-- lint-gate-feedback:v1:{NUMBER}:{HEAD}:{RUN} -->"
EXT_ID = f"lint-gate-rc3-canary:{NUMBER}:{HEAD}:{RUN}"


class FakeGitHub:
    def __init__(self, *, head=HEAD, associated=True, comments=None, full_comment_pages=False,
                 move_after_check=False, source_conclusion="success"):
        self.head = head
        self.associated = associated
        self.comments = list(comments or [])
        self.full_comment_pages = full_comment_pages
        self.move_after_check = move_after_check
        self.source_conclusion = source_conclusion
        self.checks = []
        self.calls = []
        self.next_id = 100

    def __call__(self, path, method="GET", body=None):
        self.calls.append((path, method, body))
        if path == f"/repos/{publisher.REPOSITORY}":
            return {"id": publisher.REPOSITORY_ID, "private": True}
        if path.endswith("/actions/workflows/rc3-qualification.yml"):
            return {"id": 77}
        if path.endswith(f"/actions/runs/{RUN}"):
            prs = [{"number": NUMBER, "head": {"sha": HEAD}}] if self.associated else []
            return {
                "id": RUN,
                "repository": {"id": publisher.REPOSITORY_ID},
                "workflow_id": 77,
                "event": "pull_request_target",
                "status": "completed",
                "conclusion": self.source_conclusion,
                "pull_requests": prs,
                "html_url": f"https://github.com/{publisher.REPOSITORY}/actions/runs/{RUN}",
            }
        if path.endswith(f"/pulls/{NUMBER}"):
            return {
                "number": NUMBER,
                "state": "open",
                "base": {"ref": "main", "sha": BASE},
                "head": {"sha": self.head},
            }
        if "/check-runs?" in path:
            return {"total_count": len(self.checks), "check_runs": list(self.checks)}
        if path == f"/repos/{publisher.REPOSITORY}/check-runs" and method == "POST":
            item = {"id": self.next_id, "app": {"id": publisher.APP_ID}, **body}
            self.next_id += 1
            self.checks.append(item)
            if self.move_after_check:
                self.head = "c" * 40
            return item
        if "/check-runs/" in path and method == "PATCH":
            item = next(item for item in self.checks if str(item["id"]) == path.rsplit("/", 1)[1])
            item.update(body)
            return item
        if "/issues/" in path and "/comments?" in path:
            return ([{"id": i, "body": "unrelated", "user": self.bot()} for i in range(100)]
                    if self.full_comment_pages else list(self.comments))
        if path == f"/repos/{publisher.REPOSITORY}/issues/{NUMBER}/comments" and method == "POST":
            item = {"id": self.next_id, "body": body["body"], "user": self.bot()}
            self.next_id += 1
            self.comments.append(item)
            return item
        if path.startswith(f"/repos/{publisher.REPOSITORY}/issues/comments/"):
            item = next(item for item in self.comments if str(item["id"]) == path.rsplit("/", 1)[1])
            if method == "PATCH":
                item["body"] = body["body"]
            return item
        raise AssertionError((path, method))

    @staticmethod
    def bot():
        return {"id": publisher.BOT_ID, "login": publisher.BOT_LOGIN, "type": "Bot"}


def make_artifact(directory, native_exit=0, *, blocking=False, report=True):
    root = Path(directory)
    root.mkdir(parents=True, exist_ok=True)
    manifest = {
        "version": 1,
        "repository_id": publisher.REPOSITORY_ID,
        "pull_request": NUMBER,
        "head": HEAD,
        "base": BASE,
        "source_run": RUN,
        "source_conclusion": "success",
        "expected": "blocking" if blocking else "passed",
        "image": publisher.IMAGE,
        "native_exit": native_exit,
        "report_sha256": None,
    }
    if report:
        payload = json.dumps(
            {
                "comparison": {"base_revision": BASE, "candidate_revision": HEAD},
                "findings": ([{"status": "blocking"}] if blocking else []),
                "diagnostics": [],
            }
        ).encode()
        (root / "report.json").write_bytes(payload)
        manifest["report_sha256"] = hashlib.sha256(payload).hexdigest()
    (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


def env(directory, expected="passed"):
    return {
        "PR_NUMBER": str(NUMBER),
        "SOURCE_RUN": str(RUN),
        "EXPECTED_HEAD": HEAD,
        "EXPECTED_OUTCOME": expected,
        "ARTIFACT_DIR": str(directory),
    }


class PublisherTests(unittest.TestCase):
    def test_pass_and_blocking_publish_actual_conclusions(self):
        for expected, native, want_conclusion in (("passed", 0, "success"), ("blocking", 1, "failure")):
            with self.subTest(expected=expected), tempfile.TemporaryDirectory() as directory:
                make_artifact(directory, native, blocking=expected == "blocking")
                gh = FakeGitHub()
                self.assertTrue(publisher.publish(env(directory, expected), gh))
                self.assertEqual(gh.checks[0]["conclusion"], want_conclusion)
                self.assertEqual(len(gh.comments), 1)
                self.assertIn(f"Actual RC3 outcome: **{expected}**", gh.comments[0]["body"])

    def test_incomplete_status_is_published_honestly(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory, 2, report=False)
            gh = FakeGitHub()
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("outcome: **incomplete**", gh.comments[0]["body"])

    def test_replay_updates_one_check_and_one_comment(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub()
            publisher.publish(env(directory), gh)
            publisher.publish(env(directory), gh)
            self.assertEqual(len(gh.checks), 1)
            self.assertEqual(len(gh.comments), 1)
            self.assertEqual(gh.calls[-1][0], f"/repos/{publisher.REPOSITORY}/pulls/{NUMBER}")

    def test_duplicate_comment_markers_fail_before_writes(self):
        duplicate = {"id": 1, "body": MARKER, "user": FakeGitHub.bot()}
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(comments=[duplicate, {**duplicate, "id": 2}])
            with self.assertRaisesRegex(publisher.PublishError, "Duplicate PR comment"):
                publisher.publish(env(directory), gh)
            self.assertEqual(gh.checks, [])

    def test_superseded_head_gets_neutral_per_run_feedback(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(head="c" * 40)
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("superseded before publication", gh.comments[0]["body"])

    def test_cancelled_source_run_cannot_turn_a_pass_report_green(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(source_conclusion="cancelled")
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("outcome: **cancelled before scanning**", gh.comments[0]["body"])
            self.assertIn("qualification run concluded `cancelled`", gh.comments[0]["body"])

    def test_cancelled_terminal_replay_updates_one_neutral_result(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(source_conclusion="cancelled")
            publisher.publish(env(directory), gh)
            publisher.publish(env(directory), gh)
            self.assertEqual(len(gh.checks), 1)
            self.assertEqual(len(gh.comments), 1)
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("cancelled before scanning", gh.comments[0]["body"])

    def test_other_unsuccessful_terminal_results_never_scan_green(self):
        expected = {
            "failure": ("failed", "failure"),
            "timed_out": ("incomplete", "neutral"),
            "action_required": ("incomplete", "neutral"),
            "skipped": ("incomplete", "neutral"),
            "startup_failure": ("incomplete", "neutral"),
            "neutral": ("incomplete", "neutral"),
        }
        for source_conclusion, (label, conclusion) in expected.items():
            with self.subTest(source_conclusion=source_conclusion), tempfile.TemporaryDirectory() as directory:
                make_artifact(directory)
                gh = FakeGitHub(source_conclusion=source_conclusion)
                self.assertFalse(publisher.publish(env(directory), gh))
                self.assertEqual(gh.checks[0]["conclusion"], conclusion)
                self.assertIn(label, gh.checks[0]["output"]["title"])

    def test_missing_run_association_is_incomplete_not_inferred(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(associated=False)
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("did not provide exact PR/head run association", gh.comments[0]["body"])

    def test_failed_qualify_run_does_not_publish_a_scanner_pass(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(source_conclusion="failure")
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "failure")
            self.assertIn("outcome: failed", gh.checks[0]["output"]["title"])
            self.assertIn("qualification run concluded `failure`", gh.comments[0]["body"])

    def test_comment_pagination_exhaustion_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(full_comment_pages=True)
            with self.assertRaisesRegex(publisher.PublishError, "pagination limit"):
                publisher.publish(env(directory), gh)
            self.assertEqual(gh.checks, [])

    def test_head_move_during_write_is_downgraded_to_superseded(self):
        with tempfile.TemporaryDirectory() as directory:
            make_artifact(directory)
            gh = FakeGitHub(move_after_check=True)
            self.assertFalse(publisher.publish(env(directory), gh))
            self.assertEqual(gh.checks[0]["conclusion"], "neutral")
            self.assertIn("superseded during publication", gh.comments[0]["body"])


class WorkflowIsolationTests(unittest.TestCase):
    def test_read_and_write_tokens_are_separated_and_narrow(self):
        text = (SCRIPT.parents[1] / ".github/workflows/publish-rc3-canary.yml").read_text()
        scan = text.split("\n  publish:\n", 1)[0]
        writer = text.split("\n  publish:\n", 1)[1]
        self.assertIn("permission-actions: read", scan)
        self.assertIn("permission-contents: read", scan)
        self.assertNotIn("permission-checks: write", scan)
        self.assertNotIn("permission-pull-requests: write", scan)
        self.assertIn("permission-actions: read", writer)
        self.assertIn("permission-checks: write", writer)
        self.assertIn("permission-pull-requests: write", writer)
        self.assertNotIn("permission-contents: write", text)

    def test_candidate_is_read_only_and_scanner_has_no_network(self):
        text = (SCRIPT.parents[1] / ".github/workflows/publish-rc3-canary.yml").read_text()
        scan = text.split("\n  publish:\n", 1)[0]
        self.assertIn("--network none", scan)
        self.assertIn("$candidate:/candidate:ro", scan)
        self.assertNotIn("$GITHUB_WORKSPACE:$GITHUB_WORKSPACE", scan)
        self.assertIn("if: steps.verify.outputs.source_conclusion == 'success'", scan)


if __name__ == "__main__":
    unittest.main()
