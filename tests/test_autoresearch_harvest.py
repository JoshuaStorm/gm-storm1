"""Offline tests for proposal harvesting bookkeeping."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from tools.autoresearch import harvest


class Harvest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_diff_policy_allows_rust_and_rejects_core_python(self):
        rust = (
            "diff --git a/crates/gm1-lut/src/lib.rs b/crates/gm1-lut/src/lib.rs\n"
            "@@ -1 +1 @@\n-old\n+new\n"
        )
        self.assertEqual(
            harvest.validate_diff(rust), ["crates/gm1-lut/src/lib.rs"]
        )
        python = rust.replace("gm1-lut/src/lib.rs", "gm1-firmware/src/lib.py")
        with self.assertRaises(harvest.UnclearProposal):
            harvest.validate_diff(python)

    def test_cosim_requires_code_or_test_changes(self):
        with self.assertRaises(harvest.UnclearProposal):
            harvest.validate_category("cosim", ["docs/COSIM_SEMANTIC_COVERAGE.md"])
        harvest.validate_category("cosim", ["tests/e2e/test_mn103_arm_cosim.py"])

    def test_existing_pr_registry_lookup(self):
        registry = {
            "targets": {
                "tools/coverage_report.py": {
                    "number": 7,
                    "branch": "autoresearch/existing",
                }
            }
        }
        with patch.object(harvest, "read_registry", return_value=registry):
            existing = harvest.find_existing_pr(
                "owner/repo", ["tools/coverage_report.py"]
            )
        self.assertEqual(existing["number"], 7)
        self.assertEqual(existing["headRefName"], "autoresearch/existing")

    def test_extract_requires_one_explicit_diff(self):
        with self.assertRaises(harvest.UnclearProposal):
            harvest.extract_diff("no patch here")
        with self.assertRaises(harvest.UnclearProposal):
            harvest.extract_diff("```diff\nnot a diff\n```")

    def test_label_check_uses_github_api(self):
        with patch.object(harvest.subprocess, "run", return_value=Mock(returncode=0)) as run:
            harvest.ensure_label("owner/repo")
        self.assertEqual(run.call_args.args[0][1], "api")

    def test_discovers_worker_proposals_and_ignores_failed_harvests(self):
        folder = self.root / "build/autoresearch/round-robin-revision-model/worker-0"
        folder.mkdir(parents=True)
        proposal = folder / "proposals/rust-0001.md"
        proposal.parent.mkdir()
        proposal.write_text("proposal")
        row = {
            "at": "now",
            "status": "proposal",
            "proposal": "proposals/rust-0001.md",
            "digest": "abc123",
        }
        (folder / "round-robin.jsonl").write_text(json.dumps(row) + "\n")
        with patch.object(harvest, "ROOT", self.root):
            self.assertEqual(harvest.proposals()[0][1], proposal)
            harvest.record(
                {"proposal_digest": "abc123", "status": "error", "error": "retry"}
            )
            self.assertEqual(harvest.harvested_digests(), set())
            harvest.record({"proposal_digest": "abc123", "pr": "https://example/pr/1"})
            self.assertEqual(harvest.harvested_digests(), {"abc123"})


if __name__ == "__main__":
    unittest.main()
