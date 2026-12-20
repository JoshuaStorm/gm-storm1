"""Automated unittest suite for the Z3 CEGIS superoptimizer and ARMv7-A NEON ABI audit."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO_ROOT / "tools" / "superopt"))

import cegis_arm  # noqa: E402


class TestSuperoptAndNeonAbi(unittest.TestCase):
    def test_dirty_run(self):
        self.assertTrue(cegis_arm.verify_dirty_run()["verified"])

    def test_cegis_to_q12(self) -> None:
        res = cegis_arm.cegis_to_q12()
        self.assertTrue(res["verified"])
        self.assertEqual(res["ops"], 2)
        self.assertIn("ASR #8", res["synthesized_arm"])
        self.assertIn("USAT r0, #12", res["synthesized_arm"])

    def test_cegis_tetrahedron_table(self) -> None:
        res = cegis_arm.cegis_tetrahedron_table()
        self.assertTrue(res["verified"])
        self.assertEqual(res["unreachable_indices"], [3, 4])
        self.assertEqual(
            res["table_offsets"],
            [
                (1089, 1122),
                (1089, 1090),
                (33, 1122),
                (1089, 1090),
                (1089, 1090),
                (1, 1090),
                (33, 34),
                (1, 34),
            ],
        )

    def test_bt601_bounds(self) -> None:
        res = cegis_arm.verify_bt601_bounds()
        self.assertTrue(res["verified"])
        self.assertTrue(res["y_clamp_eliminated"])
        self.assertEqual(res["uv_bounds"], [0, 256])

    def test_grain_asym_neon(self) -> None:
        res = cegis_arm.verify_grain_asym_neon()
        self.assertTrue(res["verified"])
        self.assertTrue(res["max_u16_safe"])
        self.assertTrue(res["vqdmulh_s16_safe"])
        self.assertTrue(res["black_white_clean"])

    def test_grain_tile_geometry_and_scale_bounds(self) -> None:
        geo = cegis_arm.verify_grain_tile_geometry()
        self.assertTrue(geo["verified"])
        self.assertEqual(geo["luma_joint_period"], 5622187)
        scales = cegis_arm.verify_grain_scale_bounds()
        self.assertTrue(scales["verified"])
        self.assertEqual(scales["bell_max"], 4048)
        self.assertEqual(scales["asym_max"], 4255)

    def test_glitch_twirl_and_bake_opacity_bounds(self) -> None:
        twirl = cegis_arm.verify_glitch_twirl_bounds()
        self.assertTrue(twirl["verified"])
        self.assertEqual(twirl["angle_max"], 32)
        self.assertGreater(twirl["legacy_i32_overflow_witness"][2], 2**31 - 1)
        bake = cegis_arm.verify_bake_opacity_bounds()
        self.assertTrue(bake["verified"])

    def test_audit_neon_asm_abi(self) -> None:
        res = cegis_arm.audit_neon_asm_abi()
        self.assertTrue(res["verified"])
        self.assertEqual(res["callee_saved_violations"], 0)
        self.assertGreaterEqual(res["neon_asm_blocks_audited"], 4)


if __name__ == "__main__":
    unittest.main()
