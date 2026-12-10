"""Automated ARMv7-A Unicorn performance budget regression tests."""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import perf_bench  # type: ignore  # noqa: E402


class TestArmPerfBudgets(unittest.TestCase):
    def test_realistic_workflow_instruction_budgets(self) -> None:
        metrics = {m["name"]: m for m in perf_bench.run_all_benchmarks()}

        # Baseline regression ceilings (ARMv7-A instruction counts)
        self.assertLess(metrics["workflow_1btn_iso_dial_tick"]["insns"], 50_000)
        self.assertLess(metrics["workflow_hud_render_720x480"]["insns"], 10_000_000)
        self.assertLess(metrics["workflow_isp_lut_upload_10x10x10"]["insns"], 500_000)
        self.assertLess(metrics["workflow_slider_rebake_33_and_solve"]["insns"], 90_000_000)
        self.assertLess(metrics["workflow_mode_b_yuyv_720x480_est"]["insns"], 220_000_000)


if __name__ == "__main__":
    unittest.main()
