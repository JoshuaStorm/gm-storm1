"""Offline CI duration and SVG checks. No GitHub credentials needed."""

import json
import unittest
from unittest.mock import patch
from xml.etree import ElementTree

from tools import plot_ci_runtime as ci


class TestRuntime(unittest.TestCase):
    def setUp(self):
        self.run_data = {
            "id": 170,
            "run_attempt": 1,
            "run_number": 33,
            "head_sha": "a" * 40,
        }
        self.jobs = [
            {
                "name": name,
                "started_at": "2026-12-18T18:00:05Z",
                "completed_at": "2026-12-18T18:01:00Z",
                "conclusion": "success",
            }
            for name in sorted(ci.REQUIRED)
        ]
        self.jobs[0]["started_at"] = "2026-12-18T18:00:00Z"
        self.jobs[-1]["completed_at"] = "2026-12-18T18:02:00Z"

    def test_parallel_wall_time(self):
        row = ci.sample(self.run_data, self.jobs)
        self.assertEqual(row["seconds"], 120)
        self.assertIn("2m 00s", ci.render_svg([row]))
        self.assertIsNone(ci.sample(self.run_data, self.jobs[1:]))
        for status in ("skipped", "cancelled", "failure"):
            self.jobs[1]["conclusion"] = status
            self.assertIsNone(ci.sample(self.run_data, self.jobs))

    def test_deduplicate_and_ignore_reruns(self):
        runs = {
            "workflow_runs": [
                self.run_data,
                {**self.run_data, "run_attempt": 2, "id": 171},
            ]
        }
        jobs = {"jobs": self.jobs, "total_count": len(self.jobs)}
        with patch.object(ci, "api", side_effect=[runs, jobs, runs]):
            rows = ci.refresh([])
            self.assertEqual(ci.refresh(rows), rows)
        self.assertEqual([row["id"] for row in rows], [170])

    def test_current_chart(self):
        records = json.loads(ci.LOG.read_text())
        self.assertEqual(len(records), len({r["id"] for r in records}))
        self.assertTrue(all(r["jobs"] >= 5 for r in records))
        svg = ci.render_svg(records)
        self.assertEqual(svg, ci.OUT.read_text())
        self.assertTrue(ElementTree.fromstring(svg).tag.endswith("svg"))
