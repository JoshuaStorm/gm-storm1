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

    def test_preflight_falls_back_to_last_built_when_dist_stale_and_records_omitted(self) -> None:
        valid_fw = gm1_bringup.DIST_FW
        manifest = json.loads(valid_fw.with_name("manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest.get("omitted_components"), ["eep", "other"])
        with tempfile.TemporaryDirectory(prefix="gm1-last-built-") as td:
            stale_dist = Path(td) / "missing_dist" / "GM1__V11.bin"
            pointer = Path(td) / "last_built.json"
            pointer.write_text(json.dumps({"fw_path": str(valid_fw)}), encoding="utf-8")
            with patch.object(gm1_bringup, "DIST_FW", stale_dist), patch.object(
                gm1_bringup, "LAST_BUILT_JSON", pointer
            ):
                self.assertEqual(gm1_bringup.resolve_default_dist_fw(), valid_fw)
                self.assertEqual(gm1_bringup.cmd_preflight(), 0)

    def test_probe_and_backup_dry_run(self) -> None:
        self.assertEqual(gm1_bringup.run_probe_steps(["inspect", "settings", "window"], dry_run=True), 0)
        self.assertEqual(gm1_bringup.run_probe_steps(["program", "secondary"], dry_run=True), 0)

    def test_stage_sd_copies_and_verifies_crc32(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-sd-test-") as td:
            sd_root = Path(td)
            rc = gm1_bringup.cmd_stage_sd(sd_root, gm1_bringup.DIST_FW, dry_run=False)
            self.assertEqual(rc, 0)
            # Experimental builds MUST NOT occupy the camera-recognized updater filename.
            self.assertFalse((sd_root / gm1_bringup.STOCK_SD_FILENAME).exists())
            exp_dst = sd_root / gm1_bringup.EXPERIMENTAL_SD_FILENAME
            self.assertTrue(exp_dst.is_file())
            self.assertTrue((sd_root / gm1_bringup.EXPERIMENTAL_RECEIPT_FILENAME).is_file())
            self.assertTrue((sd_root / "PRIVATE" / "LUMIX" / "LUTS" / "CUSTOM").is_dir())
            # Readback verification passes with matching digest and rejects a mismatched digest.
            exp_sha = gm1_bringup.sha256_file(gm1_bringup.DIST_FW)
            self.assertEqual(
                gm1_bringup.cmd_verify_sd(sd_root, expected_sha256=exp_sha, kind="experimental"), 0
            )
            with self.assertRaises(ValueError):
                gm1_bringup.cmd_verify_sd(sd_root, expected_sha256="0" * 64, kind="experimental")

    def test_stage_sd_pinned_stock_uses_updater_filename(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-sd-stock-") as td:
            sd_root = Path(td)
            rc = gm1_bringup.cmd_stage_sd(
                sd_root,
                gm1_bringup.OFFICIAL_FW,
                dry_run=False,
                kind="stock",
                expected_sha256=gm1_bringup.OFFICIAL_SHA256,
            )
            self.assertEqual(rc, 0)
            self.assertTrue((sd_root / gm1_bringup.STOCK_SD_FILENAME).is_file())
            self.assertFalse((sd_root / gm1_bringup.EXPERIMENTAL_SD_FILENAME).exists())
            self.assertEqual(
                gm1_bringup.cmd_verify_sd(
                    sd_root, kind="stock", expected_sha256=gm1_bringup.OFFICIAL_SHA256
                ),
                0,
            )

    def test_issue_40_copied_package_without_manifest_rejected_in_dry_run_and_live(self) -> None:
        import shutil
        with tempfile.TemporaryDirectory(prefix="gm1-issue40-") as td:
            td_p = Path(td)
            sd_root = td_p / "sd"
            sd_root.mkdir()
            copied = td_p / "copied_only.bin"
            shutil.copy2(gm1_bringup.DIST_FW, copied)
            for dry in (True, False):
                with self.assertRaises(ValueError):
                    gm1_bringup.cmd_stage_sd(sd_root, copied, dry_run=dry)
            self.assertEqual(list(sd_root.iterdir()), [])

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

    def test_check_revision_recognizes_decoded_official_0110(self) -> None:
        prog = ROOT / "build" / "gm1-v11-decoded" / "00_program.decoded.bin"
        rev = gm1_bringup.evidence.inspect_program_revision(prog)
        self.assertTrue(rev["recognized"])
        self.assertEqual(rev["profile"], "gm1-official-0110")
        self.assertEqual(rev["revision_words"], ["0x0110", "0x0110"])
        self.assertEqual(
            rev["expected_digests"]["program_sha256"],
            gm1_bringup.EXPECTED_MAIN_SHA256,
        )
        self.assertEqual(
            rev["expected_digests"]["secondary_sha256"],
            gm1_bringup.EXPECTED_SEC_SHA256,
        )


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

    def test_issue_40_provenance_substitution_interruption_and_preexisting_guards(self) -> None:
        import struct
        import zlib

        def make_v2(fill: bytes) -> bytes:
            body = fill * 0x1000
            hdr = bytearray(0x200)
            struct.pack_into("<I", hdr, 0x40, zlib.crc32(body) & 0xFFFFFFFF)
            return bytes(hdr) + body

        with tempfile.TemporaryDirectory(prefix="gm1-prov-") as td:
            root = Path(td)
            (root / "build").mkdir()
            payload = root / "build" / "gm1-payload.bin"
            payload.write_bytes(b"CUR_PAYLOAD_V2")
            payload_sha = gm1_bringup.sha256_file(payload)

            pkg_dir = root / "pkg"
            pkg_dir.mkdir()
            fw = pkg_dir / "GM1__V11.bin"
            fw.write_bytes(make_v2(b"\xAA"))
            fw_sha = gm1_bringup.sha256_file(fw)
            manifest = pkg_dir / "manifest.json"
            manifest.write_text(json.dumps({
                "model": "DMC-GM1",
                "output_sha256": fw_sha,
                "arm_payload": {"sha256": payload_sha},
            }))

            alt_fw = root / "alt_valid_crc.bin"
            alt_fw.write_bytes(make_v2(b"\xBB"))

            sd = root / "sd"
            sd.mkdir()
            keep = sd / "KEEP.TXT"
            keep.write_text("preserve-me")

            with patch.object(gm1_bringup, "ROOT", root), patch.object(
                gm1_bringup, "DIST_FW", fw
            ):
                # 1. Missing metadata (copied package alone) fails in dry-run and live.
                for dry in (True, False):
                    with self.assertRaises(ValueError):
                        gm1_bringup.cmd_stage_sd(sd, alt_fw, dry_run=dry)
                self.assertEqual([p.name for p in sd.iterdir()], ["KEEP.TXT"])

                # 2. Stale payload in manifest fails even with valid CRC32.
                manifest.write_text(json.dumps({
                    "model": "DMC-GM1",
                    "output_sha256": fw_sha,
                    "arm_payload": {"sha256": "1" * 64},
                }))
                with self.assertRaises(ValueError):
                    gm1_bringup.cmd_stage_sd(sd, fw, dry_run=True)
                # Restore valid manifest.
                manifest.write_text(json.dumps({
                    "model": "DMC-GM1",
                    "output_sha256": fw_sha,
                    "arm_payload": {"sha256": payload_sha},
                }))

                # 3. Interrupted copy leaves NO new updater file and preserves existing files.
                def boom_copy(src: Path, dst: Path) -> None:
                    dst.write_bytes(b"partial")
                    raise OSError("simulated card pull")

                with patch.object(gm1_bringup.shutil, "copy2", side_effect=boom_copy):
                    with self.assertRaises(OSError):
                        gm1_bringup.cmd_stage_sd(sd, fw, dry_run=False)
                self.assertEqual([p.name for p in sd.iterdir()], ["KEEP.TXT"])
                self.assertEqual(keep.read_text(), "preserve-me")

                # 4. Passing temporary-directory control (dry-run + live + readback).
                self.assertEqual(
                    gm1_bringup.cmd_stage_sd(sd, fw, dry_run=True, expected_sha256=fw_sha), 0
                )
                self.assertEqual(
                    gm1_bringup.cmd_stage_sd(sd, fw, dry_run=False, expected_sha256=fw_sha), 0
                )
                self.assertFalse((sd / gm1_bringup.STOCK_SD_FILENAME).exists())
                exp_dst = sd / gm1_bringup.EXPERIMENTAL_SD_FILENAME
                self.assertTrue(exp_dst.is_file())
                self.assertEqual(
                    gm1_bringup.cmd_verify_sd(
                        sd, expected_sha256=fw_sha, kind="experimental", manifest_path=manifest
                    ),
                    0,
                )

                # 5. Pre-existing destination is rejected in both dry-run and live without clobbering.
                for dry in (True, False):
                    with self.assertRaises(FileExistsError):
                        gm1_bringup.cmd_stage_sd(sd, fw, dry_run=dry)
                self.assertEqual(gm1_bringup.sha256_file(exp_dst), fw_sha)

                # 6. CRC-valid substitution on SD readback is caught and rejected.
                exp_dst.write_bytes(alt_fw.read_bytes())
                with self.assertRaises(ValueError):
                    gm1_bringup.cmd_verify_sd(
                        sd, expected_sha256=fw_sha, kind="experimental", manifest_path=manifest
                    )
                # Unsafe experimental image placed at camera updater filename is also rejected.
                (sd / gm1_bringup.STOCK_SD_FILENAME).write_bytes(alt_fw.read_bytes())
                with self.assertRaises(ValueError):
                    gm1_bringup.cmd_verify_sd(sd, kind="stock")

    def test_check_sd_clean_accepts_stock_tree_and_rejects_updaters(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-clean-sd-") as td:
            sd = Path(td)
            (sd / "DCIM" / "100_PANA").mkdir(parents=True)
            (sd / "DCIM" / "100_PANA" / "P1000001.JPG").write_bytes(b"jpg")
            (sd / "MISC").mkdir()
            self.assertEqual(gm1_bringup.cmd_check_sd_clean(sd), 0)

            for bad in (
                "GM1__V11.bin",
                "GM1__V11.experimental.bin",
                "GM1.upd",
                "gm1e.upd",
                "GM1.AHX",
                "CUSTOM.BIN",
            ):
                f = sd / bad
                f.write_bytes(b"x")
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    gm1_bringup.cmd_check_sd_clean(sd)
                f.unlink()
            self.assertEqual(gm1_bringup.cmd_check_sd_clean(sd), 0)

    def test_check_revision_guards_and_capture_dir_repeat_check(self) -> None:
        import struct

        with tempfile.TemporaryDirectory(prefix="gm1-rev-") as td:
            root = Path(td)
            # Too small rejected
            tiny = root / "tiny.bin"
            tiny.write_bytes(b"\x00" * 512)
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.inspect_program_revision(tiny)

            # Matching revision words WITHOUT matching 0x400..0x800 guard page -> unrecognized
            cap = root / "gm1-usb-window-test"
            res = cap / "result"
            res.mkdir(parents=True)
            win = bytearray(0x2000)
            struct.pack_into("<HH", win, 0x6A0, 0x0111, 0x0111)
            (res / "program-window.bin").write_bytes(win)
            (res / "program-window-repeat.bin").write_bytes(win)
            report = gm1_bringup.evidence.inspect_program_revision(cap)
            self.assertFalse(report["recognized"])
            self.assertEqual(report["profile"], "unrecognized")
            self.assertEqual(report["revision_words"], ["0x0111", "0x0111"])
            self.assertTrue(report["repeat_window_checked"])
            self.assertTrue(report["repeat_window_equal"])

            # Forward/reverse repeat mismatch raises immediately
            bad_rep = bytearray(win)
            bad_rep[0] ^= 0xFF
            (res / "program-window-repeat.bin").write_bytes(bad_rep)
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.inspect_program_revision(cap)

            # Matching both words AND guard page recognizes the profile
            (res / "program-window-repeat.bin").write_bytes(win)
            synthetic_profiles = {
                "0111": {
                    **gm1_bringup.evidence.GM1_PROFILES["0111"],
                    "guard_page_0x400_sha256": report["guard_page_0x400_sha256"],
                }
            }
            with patch.object(gm1_bringup.evidence, "GM1_PROFILES", synthetic_profiles):
                ok = gm1_bringup.evidence.inspect_program_revision(cap)
                self.assertTrue(ok["recognized"])
                self.assertEqual(ok["profile"], "gm1-factory-0111")

    def test_verify_backup_pair_supports_0110_and_0111_and_rejects_mixed(self) -> None:
        spec10 = gm1_bringup.evidence.GM1_PROFILES["0110"]
        spec11 = gm1_bringup.evidence.GM1_PROFILES["0111"]

        def make_rep(secondary: bool, sha: str) -> str:
            return json.dumps({
                "model": "DMC-GM1",
                "mode": "secondary" if secondary else "program",
                "complete": True,
                "errors": [],
                "program_file_base": "0x41400000" if secondary else "0x40000000",
                "verified_prefix_bytes": 0x360000 if secondary else 0x900000,
                "program_sha256": sha,
            })

        with patch("subprocess.run") as run:
            run.side_effect = [
                type("R", (), {"stdout": make_rep(False, spec11["program_sha256"])})(),
                type("R", (), {"stdout": make_rep(True, spec11["secondary_sha256"])})(),
            ]
            out = gm1_bringup.evidence.verify_backup_pair(
                Path("verifier"), Path("main"), Path("sec"), profile="auto"
            )
            self.assertEqual(out["profile"], "gm1-factory-0111")

            # Mixed 0110 main + 0111 secondary MUST fail
            run.side_effect = [
                type("R", (), {"stdout": make_rep(False, spec10["program_sha256"])})(),
                type("R", (), {"stdout": make_rep(True, spec11["secondary_sha256"])})(),
            ]
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.verify_backup_pair(
                    Path("verifier"), Path("main"), Path("sec"), profile="auto"
                )

    def test_verify_archive_pair_and_init_run_template(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-arch-") as td:
            root = Path(td)
            a1, a2 = root / "copy1", root / "copy2"
            (a1 / "sub").mkdir(parents=True)
            (a2 / "sub").mkdir(parents=True)
            (a1 / "sub" / "flash.bin").write_bytes(b"gm1-data")
            (a2 / "sub" / "flash.bin").write_bytes(b"gm1-data")
            (a1 / ".DS_Store").write_bytes(b"mac-noise")

            res = gm1_bringup.evidence.verify_archive_pair(a1, a2)
            self.assertTrue(res["verified"])
            self.assertEqual(res["file_count"], 1)
            self.assertEqual(res["total_bytes"], 8)

            # Same path rejected
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.verify_archive_pair(a1, a1)
            # Corrupted byte rejected
            (a2 / "sub" / "flash.bin").write_bytes(b"gm1-corrupt")
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.verify_archive_pair(a1, a2)
            # Missing file rejected
            (a2 / "sub" / "flash.bin").unlink()
            with self.assertRaises(ValueError):
                gm1_bringup.evidence.verify_archive_pair(a1, a2)

            # init-run creates valid starter JSON and refuses overwrite
            tpl = root / "runs" / "stock_run.json"
            self.assertEqual(
                gm1_bringup.cmd_init_run(
                    tpl, setup_id="gm1-day1-12-32", setup="DMC-GM1 stock baseline"
                ),
                0,
            )
            data = json.loads(tpl.read_text(encoding="utf-8"))
            self.assertEqual(data["model"], "DMC-GM1")
            self.assertEqual(data["setup_id"], "gm1-day1-12-32")
            self.assertEqual(data["firmware_sha256"], gm1_bringup.OFFICIAL_SHA256)
            with self.assertRaises(FileExistsError):
                gm1_bringup.cmd_init_run(
                    tpl, setup_id="gm1-day1-12-32", setup="overwrite attempt"
                )

    def test_probe_creates_captures_dir_on_live_and_supports_resume_dry_run(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-probe-dir-") as td:
            vendor = Path(td)
            probe_sh = vendor / "tools" / "run_gm1_usb_probe.sh"
            probe_sh.parent.mkdir(parents=True)
            probe_sh.write_text("#!/bin/sh\nexit 0\n")
            with patch.object(gm1_bringup, "VENDOR", vendor), patch.object(
                gm1_bringup, "USB_PROBE", probe_sh
            ):
                self.assertEqual(gm1_bringup.run_probe_steps(["inspect"], dry_run=True), 0)
                self.assertFalse((vendor / "captures").exists())
                with patch("subprocess.run") as sub:
                    self.assertEqual(gm1_bringup.run_probe_steps(["inspect"], dry_run=False), 0)
                    self.assertTrue((vendor / "captures").is_dir())
                    sub.assert_called_once()
                self.assertEqual(
                    gm1_bringup.run_probe_resume(vendor / "captures" / "partial", dry_run=True),
                    0,
                )


if __name__ == "__main__":
    unittest.main()
