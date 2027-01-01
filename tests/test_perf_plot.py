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
        self.assertIn("720×480 Live Preview Runtime", svg)
        self.assertIn("440 KiB Code-Cave Limit", svg)
        self.assertNotIn("&amp;amp;", svg)
        # ModeB is capture-only and must stay out of the 720x480 live-preview runtime panel.
        preview_panel = svg.split("720×480 Live Preview Runtime", 1)[1].split("ARMv7-A Firmware Payload", 1)[0]
        self.assertNotIn("Mode B", preview_panel)

    def test_live_callbacks_use_both_models_and_only_logged_samples(self) -> None:
        entries = [
            plot_perf_log.PerfEntry("2026-12-19 10:00", "abc1234", 0),
            plot_perf_log.PerfEntry(
                "2026-12-20 10:00", "def1234", 1,
                ms_opt={"live_hud_720x480": 4.25, "live_peaking_720x480": 9.88},
                ms_cons={"live_hud_720x480": 8.96, "live_peaking_720x480": 20.97},
            ),
        ]
        self.assertNotIn("Full callback", plot_perf_log.render_svg(entries[:1]))
        svg = plot_perf_log.render_svg(entries)
        root = ET.fromstring(svg)
        self.assertEqual(svg.count("16.67 ms (60 fps)"), 4)
        self.assertEqual(svg.count("33.33 ms (30 fps)"), 4)
        self.assertEqual(len(root.findall("{*}circle")), 4)
        hud, peaking = svg.split("Live HUD + focus peaking")
        self.assertIn("320 MIPS: 4.25 ms", hud)
        self.assertIn("150 MIPS: 8.96 ms", hud)
        self.assertIn("320 MIPS: 9.88 ms", peaking)
        self.assertIn("150 MIPS: 21.0 ms", peaking)

    def test_renders_valid_verification_coverage_svg(self) -> None:
        import json

        records = json.loads((ROOT / "notes" / "COVERAGE_LOG.json").read_text(encoding="utf-8"))
        self.assertGreaterEqual(len(records), 15)
        svg = plot_verification_coverage.render_svg(records)
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        i1 = svg.index("Layer 1: Host LLVM Line Coverage by Crate (%)")
        i2 = svg.index("Layer 2: Unicorn ARMv7-A Bare-Metal Reachability by Hook Group (%)")
        i3 = svg.index("Layer 3: Formal Proof Code Coverage (%)")
        self.assertTrue(i1 < i2 < i3)
        self.assertNotIn("&amp;amp;", svg)

        rows = plot_verification_coverage.compute_camera_hw_matrix()
        self.assertEqual(len(rows), len(plot_verification_coverage.CAMERA_CAPABILITIES))
        for r in rows:
            self.assertEqual(
                r["missing_cosim_tests"],
                (),
                f"Capability `{r['name']}` references missing co-sim test(s): {r['missing_cosim_tests']}",
            )
            self.assertGreaterEqual(
                len(r["missing_in_testing"]),
                60,
                f"Capability `{r['name']}` must document concrete missing/unmodeled testing gaps",
            )
            self.assertLessEqual(
                len(r["missing_lines"]),
                plot_verification_coverage.HW_MATRIX_MAX_MISSING_LINES,
                f"Capability `{r['name']}` wraps to >{plot_verification_coverage.HW_MATRIX_MAX_MISSING_LINES} lines (vertical row overflow)",
            )
            for line in r["missing_lines"]:
                self.assertLessEqual(
                    len(line),
                    plot_verification_coverage.HW_MATRIX_MISSING_WRAP_COLS,
                    f"Line `{line}` overflows horizontal column budget",
                )

        hw_svg = plot_verification_coverage.render_hw_validation_svg(rows)
        hw_root = ET.fromstring(hw_svg)
        self.assertTrue(hw_root.tag.endswith("svg"))
        self.assertIn("GM-STORM1 Camera Validation Matrix &amp; Known Testing Blind Spots", hw_svg)
        self.assertIn("WHAT IS MISSING IN TESTING", hw_svg)
        self.assertIn("HW Dump", hw_svg)
        self.assertNotIn("&amp;amp;", hw_svg)
        # Enforce that docs/media/camera_hw_validation.svg is kept freshly auto-generated.
        committed_hw = (ROOT / "docs" / "media" / "camera_hw_validation.svg").read_text(encoding="utf-8")
        self.assertEqual(
            committed_hw,
            hw_svg,
            "docs/media/camera_hw_validation.svg is stale; run tools/plot_verification_coverage.py",
        )
        cov_md = (ROOT / "docs" / "VERIFICATION_COVERAGE.md").read_text(encoding="utf-8")
        self.assertIn(
            "## Layer 4 — Dual-CPU Co-Sim & Physical Hardware Testing Gaps (Engineering Roadmap)",
            cov_md,
        )

    def test_renders_valid_ui_latency_svg(self) -> None:
        import plot_ui_latency  # type: ignore

        entries = plot_perf_log.parse_perf_log(ROOT / "notes" / "PERF_LOG.md")
        svg = plot_ui_latency.render_ui_latency_svg(entries)
        root = ET.fromstring(svg)
        self.assertTrue(root.tag.endswith("svg"))
        self.assertIn("100 ms budget", svg)
        self.assertIn("Open Quick Menu (Q.MENU)", svg)
        self.assertIn("Rapid 4x rear-dial burst", svg)
        self.assertNotIn("&amp;amp;", svg)


if __name__ == "__main__":
    unittest.main()
