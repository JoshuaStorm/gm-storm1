"""Offline tests for PR head/update monitoring."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools import monitor_pr


class PrMonitor(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.state = self.root / "state.json"
        self.journal = self.root / "journal.jsonl"

    def test_baseline_then_head_change(self):
        first = {"head": "a" * 40, "updated": "one", "state": "open", "title": "PR"}
        second = {"head": "b" * 40, "updated": "two", "state": "open", "title": "PR"}
        with patch.object(monitor_pr, "fetch", side_effect=[first, second]):
            baseline = monitor_pr.poll("owner/repo", 132, self.state, self.journal)
            changed = monitor_pr.poll("owner/repo", 132, self.state, self.journal)
        self.assertEqual(baseline["status"], "baseline")
        self.assertEqual(changed["status"], "changed")
        self.assertTrue(changed["head_changed"])
        rows = [json.loads(line) for line in self.journal.read_text().splitlines()]
        self.assertEqual([row["status"] for row in rows], ["baseline", "changed"])
        self.assertEqual(json.loads(self.state.read_text()), second)

    def test_notification_only_for_changes(self):
        current = {"head": "a" * 40, "updated": "one", "state": "open", "title": "PR"}
        with (
            patch.object(monitor_pr, "fetch", return_value=current),
            patch.object(monitor_pr, "notify") as notification,
        ):
            monitor_pr.poll("owner/repo", 132, self.state, self.journal, True)
            monitor_pr.poll("owner/repo", 132, self.state, self.journal, True)
        notification.assert_not_called()


if __name__ == "__main__":
    unittest.main()
