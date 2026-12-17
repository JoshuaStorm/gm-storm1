"""Tests for Day-1 safe hardware bring-up CLI (`tools/bringup/gm1_bringup.py`)."""
from __future__ import annotations

from pathlib import Path
import sys
import json
from unittest.mock import patch
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _artifacts import SKIP_REASON, firmware_artifacts_available  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "bringup"))
import gm1_bringup  # type: ignore  # noqa: E402


@unittest.skipUnless(firmware_artifacts_available(), SKIP_REASON)
class TestGm1Bringup(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Build a current package without depending on a developer's dist tree.
        from tools.patcher import build_fw
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        build_fw.build_firmware(Path(folder.name), skip_cargo_build=True)
        dist = patch.object(gm1_bringup, "DIST_FW", Path(folder.name) / "GM1__V11.bin")
        dist.start()
        cls.addClassCleanup(dist.stop)

    def test_stale_manifest_rejected(self):
        with patch.object(gm1_bringup, "sha256_file", return_value="invalid"):
            with self.assertRaises(ValueError):
                gm1_bringup.verify_build(gm1_bringup.DIST_FW)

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


class TestPortableBringup(unittest.TestCase):
    def test_physical_log_math_and_invalid_inputs(self) -> None:
        run = dict(model="DMC-GM1", setup="synthetic math fixture", firmware_sha256="a"*64,
                   presented_us=[0, 10000, 40000], shots_us=[[20, 100020], [200000, 400000]],
                   patches_lab=[[[50, 0, 0], [50, 3, 4]]] * 24)
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "run.json"
            path.write_text(json.dumps(run))
            result = gm1_bringup.evidence.measurements(path)
            self.assertEqual(result["presented_fps"], 50)
            self.assertEqual(result["frame_interval_ms"]["p95"], 30)
            self.assertEqual(result["shutter_to_ready_ms"]["median"], 150)
            self.assertEqual(result["delta_e_76"]["mean"], 5)
            path.write_text(json.dumps(dict(run, completed_us=[[5020, 75020, 98020], [215000, 350000, 398000]])))
            phases = gm1_bringup.evidence.measurements(path)["serial_phases_ms"]
            self.assertEqual(phases["shutter_to_processed"]["median"], 10.0)
            self.assertEqual(phases["jpeg"]["p95"], 135.0)
            self.assertEqual(phases["remaining"]["max"], 2.0)
            for key, value in [("completed_us", []), ("completed_us", [[30, 25, 50]]*2),
                               ("completed_us", [[30, 40, 100021]]*2), ("presented_us", [1,1]), ("shots_us", [[2,1]]),
                               ("patches_lab", []), ("model", "DMC-GM1S")]:
                path.write_text(json.dumps(dict(run, **{key:value})))
                with self.assertRaises(ValueError):
                    gm1_bringup.evidence.measurements(path)

    def test_matched_measurements(self):
        run = dict(model="DMC-GM1", setup="synthetic stock", setup_id="same-body",
                   firmware_sha256="a"*64, presented_us=list(range(0, 30_000_001, 20_000)),
                   shots_us=[[i*200_000, i*200_000+120_000] for i in range(30)],
                   patches_lab=[[[50, 0, 0], [50, 3, 4]]] * 24)
        with tempfile.TemporaryDirectory() as td:
            stock, candidate = Path(td)/"stock.json", Path(td)/"candidate.json"
            stock.write_text(json.dumps(run))
            compare = gm1_bringup.evidence.compare_runs
            candidate.write_text(json.dumps(dict(run, setup="synthetic bypass",
                shots_us=[[i*200_000, i*200_000+135_000] for i in range(30)])))
            delta = compare(stock, candidate)["candidate_minus_stock"]
            self.assertEqual(delta["p95_ready_ms"], 15)
            self.assertEqual(delta["presented_fps"], 0)
            for edit in [{}, dict(setup_id="other"), dict(presented_us=[0, 100]),
                         dict(shots_us=run["shots_us"][:-1]), dict(shots_us=[[1, 2]]*30)]:
                candidate.write_text(json.dumps(dict(run, **edit)))
                with self.subTest(keys=list(edit)), self.assertRaises(ValueError):
                    compare(stock, candidate)

    def test_packet_report_checks(self) -> None:
        report = dict(model="DMC-GM1", mode="resume", complete=True, errors=[],
                      program_file_base="0x40000000", verified_prefix_bytes=0x900000,
                      program_sha256=gm1_bringup.EXPECTED_MAIN_SHA256)
        with patch("subprocess.run") as run:
            args = (Path("verifier"), Path("main"), False, gm1_bringup.EXPECTED_MAIN_SHA256)
            run.return_value.stdout = json.dumps(report)
            self.assertEqual(gm1_bringup.evidence.verify_component(*args), report)
            for key, value in [("model", "DMC-GM5"), ("complete", False), ("mode", "window"),
                               ("verified_prefix_bytes", 8192), ("program_sha256", "bad")]:
                run.return_value.stdout = json.dumps(dict(report, **{key:value}))
                with self.assertRaises(ValueError):
                    gm1_bringup.evidence.verify_component(*args)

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
