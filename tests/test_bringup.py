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

    def test_stage_sd_with_recipes_bundle(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-sd-recipes-") as td:
            sd_root = Path(td)
            rc = gm1_bringup.cmd_stage_sd(
                sd_root, gm1_bringup.DIST_FW, dry_run=False, with_recipes=True
            )
            self.assertEqual(rc, 0)
            cubes, cfg_ok = gm1_bringup.verify_staged_recipes(sd_root)
            self.assertGreaterEqual(cubes, 13)
            self.assertTrue(cfg_ok)

    def test_inspect_window_finds_osd_and_markers(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-win-test-") as td:
            win = Path(td) / "window.bin"
            buf = bytearray(0x20000)
            # Place runtime markers
            buf[0x120:0x124] = b"STR1"
            buf[0x240:0x24D] = b"TOUCH RELEASE"
            # Place a synthetic 4-scanline opaque ARGB8888 OSD region at 0x00008000
            osd_off = 0x8000
            for p in range(osd_off, osd_off + 720 * 4 * 4, 4):
                buf[p] = 0x20
                buf[p + 1] = 0x80
                buf[p + 2] = 0xF0
                buf[p + 3] = 0xFF
            win.write_bytes(buf)
            report = gm1_bringup.inspect_window_dump(win, base_addr=0x33000000)
            self.assertIn("STR1", report["markers"])
            self.assertIn("TOUCH RELEASE", report["markers"])
            addrs = [c["arm_addr"] for c in report["osd_fb_candidates"]]
            self.assertIn("0x33008000", addrs)


if __name__ == "__main__":
    unittest.main()
