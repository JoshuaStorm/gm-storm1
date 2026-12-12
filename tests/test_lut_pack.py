"""Tests for batch external LUT validator & SD packager (`tools/lut_pack.py`)."""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import lut_pack  # type: ignore  # noqa: E402


class TestLutPack(unittest.TestCase):
    def test_validate_and_pack_vlt_and_3dl(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-lut-pack-") as td:
            base = Path(td)
            in_dir = base / "incoming"
            out_sd = base / "sd"
            in_dir.mkdir()

            # 1. Panasonic .vlt (17³)
            vlt_lines = ["VLT 1", "LUT_3D_SIZE 17"]
            for b in range(17):
                for g in range(17):
                    for r in range(17):
                        vlt_lines.append(
                            f"{(r * 4095) // 16} {(g * 4095) // 16} {(b * 3800) // 16}"
                        )
            (in_dir / "warm_vlog.vlt").write_text("\n".join(vlt_lines) + "\n", encoding="utf-8")

            # 2. Autodesk .3dl (17³ 10-bit)
            f3dl_lines = ["0 64 128 192 256 320 384 448 512 576 640 704 768 832 896 960 1023"]
            for b in range(17):
                for g in range(17):
                    for r in range(17):
                        f3dl_lines.append(
                            f"{(r * 1023) // 16} {(g * 1000) // 16} {(b * 960) // 16}"
                        )
            (in_dir / "cinema_2393.3dl").write_text("\n".join(f3dl_lines) + "\n", encoding="utf-8")

            report = lut_pack.validate_and_pack(in_dir, out_sd)
            self.assertEqual(len(report), 2)
            for r in report:
                self.assertEqual(r["status"], "ok")
                self.assertIn(r["recommended_mode"], ("ModeA", "ModeC"))
                self.assertLess(r["mean_de"], 1.5)

            luts_dir = out_sd / "PRIVATE" / "LUMIX" / "LUTS"
            self.assertTrue((luts_dir / "WARM_VLOG.cube").is_file())
            self.assertTrue((luts_dir / "CINEMA_2393.cube").is_file())
            self.assertTrue((luts_dir / "STORM1_CFG.BIN").is_file())
            saved_report = json.loads((luts_dir / "LUT_REPORT.json").read_text(encoding="utf-8"))
            self.assertEqual(len(saved_report), 2)


if __name__ == "__main__":
    unittest.main()
