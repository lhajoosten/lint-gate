import base64
import copy
import importlib.util
import pathlib
import unittest

script = pathlib.Path(__file__).resolve().parents[2] / "scripts" / "verify-channel-evidence.py"
spec = importlib.util.spec_from_file_location("channel_evidence", script)
channel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(channel)


class EvidenceTest(unittest.TestCase):
    def setUp(self):
        self.provider = "a" * 40
        self.head = "b" * 40
        self.base = "c" * 40
        self.candidate = "d" * 40
        self.repo = "owner/pilot"
        self.scenarios = ("default", "override", "immutable")
        self.evidence = {"format_version": 1, "provider_sha": self.provider, "repository": self.repo, "scans": {}, "publisher": {"run_id": 4, "source_run_id": 2, "app_id": 9}}
        self.api_data = {}
        for number, scenario in enumerate(self.scenarios, 1):
            revision = self.provider if scenario == "immutable" else channel.CHANNEL
            record = {"run_id": number, "pr": 7, "head": self.head, "base": self.base, "candidate": self.candidate}
            if scenario == "override":
                record["publish_report"] = True
            self.evidence["scans"][scenario] = record
            reference = {"path": f"{channel.SCANNER}@{revision.removeprefix('refs/heads/')}", "sha": self.provider}
            if scenario != "immutable":
                reference["ref"] = revision
            caller = f"uses: {reference['path']}\n"
            if scenario == "override":
                caller += "publish-report: true\n"
            path = f".github/workflows/lint-gate-rehearsal-{scenario}.yml"
            content = {"type": "file", "sha": f"blob-{scenario}", "content": base64.b64encode(caller.encode()).decode()}
            self.api_data[f"repos/{self.repo}/contents/{path}?ref={self.base}"] = content
            self.api_data[f"repos/{self.repo}/contents/{path}?ref={self.candidate}"] = content
            self.api_data[f"repos/{self.repo}/actions/runs/{number}"] = {"id": number, "event": "pull_request", "repository": {"id": 8, "full_name": self.repo}, "path": path + "@refs/pull/7/merge", "head_sha": self.head, "status": "completed", "conclusion": "success", "run_number": number, "run_attempt": 1, "referenced_workflows": [reference]}
            upload = "success" if scenario == "override" else "skipped"
            steps = [{"name": f"Record candidate 7 {self.candidate} {self.base}"}, {"name": "Record scanner provenance", "conclusion": "success"}, {"name": "Scan source", "conclusion": "success"}, {"name": "Upload the App report", "conclusion": upload}]
            self.api_data[f"repos/{self.repo}/actions/runs/{number}/jobs?per_page=100"] = {"total_count": 1, "jobs": [{"name": "complexity / complexity", "conclusion": "success", "steps": steps}]}
        policy = base64.b64encode(b'{"mode":"baseline"}').decode()
        for filename, content in (("policy.json", policy), ("baseline.json", "e30=")):
            self.api_data[f"repos/{self.repo}/contents/.lint-gate/{filename}?ref={self.base}"] = {"type": "file", "sha": "blob", "content": content}
        self.api_data[f"repos/{self.repo}/actions/runs/4"] = {"id": 4, "event": "workflow_run", "repository": {"full_name": self.repo}, "status": "completed", "conclusion": "success", "referenced_workflows": [{"path": f"{channel.PUBLISHER}@consumer-rehearsal-v1", "ref": channel.CHANNEL, "sha": self.provider}]}
        self.api_data[f"repos/{self.repo}/actions/runs/4/jobs?per_page=100"] = {"total_count": 2, "jobs": [{"id": 88, "name": "advisory / scan", "conclusion": "success", "steps": [{"name": "Record verified scanner provenance", "conclusion": "success"}, {"name": "Independently scan the verified PR merge tree", "conclusion": "success"}]}, {"name": "advisory / advisory", "conclusion": "success", "steps": [{"name": "Publish the advisory check", "conclusion": "success"}]}]}
        self.api_data[f"repos/{self.repo}/actions/jobs/88/logs"] = "2026-01-01T00:00:00Z Verified source run: 2 attempt 1\n"
        self.check_path = f"repos/{self.repo}/commits/{self.head}/check-runs?check_name=Lint+Gate+%28advisory%29&app_id=9&filter=all&per_page=100"
        self.api_data[self.check_path] = {"total_count": 1, "check_runs": [{"external_id": f"lint-gate-advisory-v1:8:{self.head}:2:1:2", "head_sha": self.head, "app": {"id": 9}, "status": "completed", "conclusion": "success"}]}

    def api(self, path):
        return copy.deepcopy(self.api_data[path])

    def verify(self):
        channel.verify(self.evidence, self.repo, self.provider, self.api)

    def test_complete_rehearsal_passes(self):
        self.verify()

    def test_moved_channel_commit_rejects_promotion(self):
        self.api_data[f"repos/{self.repo}/actions/runs/2"]["referenced_workflows"][0]["sha"] = "e" * 40
        with self.assertRaisesRegex(ValueError, "different provider commit"):
            self.verify()

    def test_candidate_cannot_change_its_rehearsal_caller(self):
        path = f"repos/{self.repo}/contents/.github/workflows/lint-gate-rehearsal-default.yml?ref={self.candidate}"
        self.api_data[path] = {"type": "file", "sha": "changed"}
        with self.assertRaisesRegex(ValueError, "changed its scanner caller"):
            self.verify()

    def test_publisher_check_is_bound_to_source_run(self):
        self.api_data[self.check_path]["check_runs"][0]["external_id"] += "0"
        with self.assertRaisesRegex(ValueError, "matching advisory check"):
            self.verify()

    def test_failed_rescan_rejects_promotion(self):
        jobs = self.api_data[f"repos/{self.repo}/actions/runs/4/jobs?per_page=100"]["jobs"]
        jobs[0]["steps"][1]["conclusion"] = "failure"
        with self.assertRaisesRegex(ValueError, "independently verify and rescan"):
            self.verify()

    def test_publisher_must_verify_the_exact_source_run(self):
        self.api_data[f"repos/{self.repo}/actions/jobs/88/logs"] = "Verified source run: 3 attempt 1\n"
        with self.assertRaisesRegex(ValueError, "different source run"):
            self.verify()

    def test_missing_baseline_rejects_promotion(self):
        path = f"repos/{self.repo}/contents/.lint-gate/baseline.json?ref={self.base}"
        self.api_data[path]["type"] = "dir"
        with self.assertRaisesRegex(ValueError, "Missing pilot"):
            self.verify()

    def test_promotion_mints_token_only_after_the_evidence_gate(self):
        workflow = (script.parents[1] / ".github/workflows/promote-consumer-channel.yml").read_text()
        verification = workflow.index("python3 scripts/verify-channel-evidence.py")
        mint = workflow.index("- name: Mint the scoped channel writer token")
        update = workflow.index("- name: Advance the existing protected channel")
        self.assertLess(verification, mint)
        self.assertLess(mint, update)
        self.assertIn("-F force=false", workflow)
        self.assertIn("LINT_GATE_CHANNEL_PROMOTION_ENABLED == 'true'", workflow)


if __name__ == "__main__":
    unittest.main()
