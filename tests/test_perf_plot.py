"""Unit tests for tools/plot_perf_log.py (PERF_LOG.md -> SVG chart generator)."""
from __future__ import annotations

from pathlib import Path
import sys
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import plot_perf_log  # type: ignore  # noqa: E402
import plot_verification_coverage  # type: ignore  # noqa: E402


class TestPerfPlot(unittest.TestCase):
    def test_parses_perf_log_and_renders_valid_svg(self) -> None:
        entries = plot_perf_log.parse_perf_log(ROOT / "notes" / "PERF_LOG.md")
        self.assertGreater(len(entries), 100)
        # Chronological ordering preserved
        timestamps = [e.timestamp for e in entries]
        self.assertEqual(timestamps, sorted(timestamps))

        svg = plot_perf_log.render_svg(entries)
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        self.assertIn("Per-Pixel Throughput", svg)
        self.assertIn("440 KiB Code-Cave Limit", svg)
        self.assertNotIn("&amp;amp;", svg)

    def test_renders_valid_verification_coverage_svg(self) -> None:
        cov = plot_verification_coverage.parse_coverage_md(
            ROOT / "docs" / "VERIFICATION_COVERAGE.md"
        )
        live = plot_verification_coverage.scan_live_repo_counts()
        self.assertGreaterEqual(live["lean_total"], 80)
        self.assertEqual(live["lean_sorrys"], 0)
        self.assertGreater(live["rust_tests"], 100)
        self.assertGreater(live["py_tests"], 50)
        svg = plot_verification_coverage.render_svg(cov, live)
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        self.assertIn("Layer 1: Host LLVM Coverage by Crate", svg)
        self.assertIn("Layer 3: Lean 4 Formal Proofs by Module", svg)
        self.assertNotIn("&amp;amp;", svg)


if __name__ == "__main__":
    unittest.main()
