"""Tests for Day-1 safe hardware bring-up CLI (`tools/bringup/gm1_bringup.py`)."""
from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "bringup"))
import gm1_bringup  # type: ignore  # noqa: E402


class TestGm1Bringup(unittest.TestCase):
    def test_preflight_passes_offline(self) -> None:
        self.assertEqual(gm1_bringup.cmd_preflight(), 0)

    def test_probe_and_backup_dry_run(self) -> None:
        self.assertEqual(gm1_bringup.run_probe_steps(["inspect", "settings", "window"], dry_run=True), 0)
        self.assertEqual(gm1_bringup.run_probe_steps(["program", "secondary"], dry_run=True), 0)

    def test_stage_sd_copies_and_verifies_crc32(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-sd-test-") as td:
            sd_root = Path(td)
            rc = gm1_bringup.cmd_stage_sd(sd_root, gm1_bringup.DIST_FW, dry_run=False)
            self.assertEqual(rc, 0)
            self.assertTrue((sd_root / "GM1__V11.bin").is_file())
            self.assertTrue((sd_root / "PRIVATE" / "LUMIX" / "LUTS" / "CUSTOM").is_dir())


if __name__ == "__main__":
    unittest.main()
