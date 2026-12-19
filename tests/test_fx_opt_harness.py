"""Regression tests for the Halation & Glitch ARMv7-A optimization harness."""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import bench_fx_opt  # type: ignore  # noqa: E402


class TestFxOptHarness(unittest.TestCase):
    def test_arm_halation_and_glitch_bit_exact_golden_sha256_and_oob_guards(self) -> None:
        bench_fx_opt.run_neon_abi_audit()
        rows = bench_fx_opt.bench_unicorn("all", verify_golden=True)
        self.assertEqual(len(rows), 8)
        for row in rows:
            self.assertIn(row["name"], bench_fx_opt.GOLDEN_ARM_SHA256)
            self.assertEqual(row["sha256_16"], bench_fx_opt.GOLDEN_ARM_SHA256[row["name"]])
            self.assertGreater(row["insns_per_px"], 0.0)


if __name__ == "__main__":
    unittest.main()
