"""Offline tests for round-robin proposals; no model or repository writes required."""

import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from tools.autoresearch import round_robin as runner


class RoundRobin(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_shared_scheduler_is_round_robin(self):
        schedule = self.root / "schedule.json"
        claimed = [runner.claim_category(schedule) for _ in range(8)]
        self.assertEqual(claimed, list(runner.CATEGORIES) * 2)
        self.assertEqual(
            runner.claim_category(schedule), runner.CATEGORIES[0]
        )

    def test_cosim_prompt_requires_semantic_coverage_contract(self):
        with patch.object(runner, "context_for", return_value=""):
            prompt = runner.prompt_for("cosim", "revision")
        self.assertIn("semantic coverage contract", prompt)
        self.assertIn("even when line/instruction coverage is high", prompt)
        self.assertIn("physical hardware", prompt)
        self.assertIn("substantial Python logic is forbidden", prompt)
        self.assertIn("Documentation-only proposals are not acceptable", prompt)

    def test_shared_stall_watchdog_resets_only_on_progress(self):
        schedule = self.root / "schedule.json"
        runner.claim_category(schedule)
        self.assertFalse(runner.stalled(schedule, 1))
        state = json.loads(schedule.read_text())
        state["last_progress"] -= 3601
        schedule.write_text(json.dumps(state))
        self.assertTrue(runner.stalled(schedule, 1))
        runner.mark_progress(schedule)
        self.assertFalse(runner.stalled(schedule, 1))

    def test_proposal_and_duplicate_are_journaled(self):
        folder = self.root / "suite"
        generate = Mock(side_effect=[("proposal", 4), ("proposal", 4)])
        records = []
        first = runner.propose("rust", folder, "revision", generate, records)
        records.append(first)
        second = runner.propose("rust", folder, "revision", generate, records)
        self.assertEqual(first["status"], "proposal")
        self.assertEqual(second["status"], "duplicate")
        self.assertTrue((folder / first["proposal"]).exists())
        self.assertEqual(len(runner.history(folder / "round-robin.jsonl")), 2)

    def test_shared_digest_dedup_across_workers(self):
        schedule = self.root / "schedule.json"
        generate = Mock(return_value=("same proposal", 2))
        with patch.object(runner, "context_for", return_value=""):
            first = runner.propose(
                "rust", self.root / "worker-0", "revision", generate, [], schedule
            )
            second = runner.propose(
                "rust", self.root / "worker-1", "revision", generate, [], schedule
            )
        self.assertEqual(first["status"], "proposal")
        self.assertEqual(second["status"], "duplicate")

    def test_offline_mode_does_not_contact_model(self):
        with (
            patch.object(runner, "ROOT", self.root),
            patch.object(runner.subprocess, "check_output", return_value="revision"),
            patch.object(runner.splash, "request") as inference,
            patch("sys.argv", ["runner"]),
        ):
            runner.main()
        inference.assert_not_called()

    def test_pool_starts_independent_workers(self):
        children = [Mock(wait=Mock(return_value=0)) for _ in range(2)]
        with (
            patch.object(runner, "ROOT", self.root),
            patch.object(runner.subprocess, "Popen", side_effect=children) as popen,
            patch("sys.argv", ["runner", "--run", "--workers", "2"]),
        ):
            runner.run_pool(SimpleNamespace(workers=2))
        self.assertEqual(popen.call_count, 2)
        self.assertEqual(
            [call.args[0][-2:] for call in popen.call_args_list],
            [["--worker-id", "0"], ["--worker-id", "1"]],
        )


if __name__ == "__main__":
    unittest.main()
