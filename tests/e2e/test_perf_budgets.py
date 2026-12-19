"""Automated ARMv7-A Unicorn performance budget regression tests."""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import perf_bench  # type: ignore  # noqa: E402


class TestArmPerfBudgets(unittest.TestCase):
    def test_shutter_scatter_is_active(self):
        import recipe_bench
        counter = perf_bench.native_counter()
        bypass = recipe_bench.capture("isp", 184, 124, counter)
        halo = recipe_bench.capture("halo", 184, 124, counter)
        self.assertNotEqual(halo["warm_sha256"], bypass["warm_sha256"])
        self.assertEqual(halo["cold_sha256"], halo["warm_sha256"])
        self.assertLess(halo["warm"], 12_000_000)

    def test_native_counter_matches_python(self):
        results = []
        for counter in (None, perf_bench.native_counter()):
            p = perf_bench.ArmProfiler(native_counter=counter)
            boot = p.profile_call(p.fn_entry)
            tick = p.profile_call(p.fn_on_input, 0, 0, 0)
            results.append((boot, tick))
        self.assertEqual(results[0], results[1])
        self.assertGreater(results[0][0][1], 100000)

    def test_realistic_workflow_instruction_budgets(self) -> None:
        metrics = {m["name"]: m for m in perf_bench.run_all_benchmarks()}

        self.assertLess(metrics["lab_tape_sensor_echo_64x32"]["insns"], 3_200_000)
        self.assertGreater(metrics["workflow_mode_b17_l1_est"]["insns"], 720 * 480)
        self.assertLess(metrics["workflow_mode_b17_l1_est"]["insns"], 58_000_000)

        # Code-cave footprint ceiling (reclaimed ~53.7 KiB via de-monomorphization & no_std ASCII float)
        self.assertLess(metrics["payload_size_bytes"]["bytes"], 365_000)

        # Tightened post-optimization regression ceilings (ARMv7-A instruction counts)
        self.assertLess(metrics["workflow_1btn_iso_dial_tick"]["insns"], 10_000)
        self.assertLess(metrics["workflow_hud_render_720x480"]["insns"], 650_000)
        self.assertLess(metrics["workflow_isp_lut_upload_10x10x10"]["insns"], 50_000)
        self.assertLess(metrics["workflow_slider_preview_10_fast"]["insns"], 70_000)
        self.assertLess(metrics["workflow_slider_rebake_33_and_solve"]["insns"], 700_000)
        self.assertLess(metrics["workflow_mode_b_yuyv_720x480_est"]["insns"], 32_000_000)
        # Four-coprime tile anti-aliasing loads four luma (and dual chroma) tiles per
        # 16 pixels; ceilings retain the same live-view latency envelope for the 4× lower
        # periodic correlation.
        self.assertLess(metrics["grain_fast_hash_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_blue_noise_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_organic_halide_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_halide_coprime_large"]["insns"], 1_900_000)
        self.assertLess(metrics["grain_color_dye_cloud_large"]["insns"], 3_750_000)
        self.assertLess(metrics["grain_fuji_xtrans_small"]["insns"], 14_500_000)
        self.assertLess(metrics["grain_fuji_xtrans_large"]["insns"], 14_500_000)
        self.assertLess(metrics["grain_poisson_boolean_large"]["insns"], 1_900_000)
        self.assertLess(metrics["grain_aniso_gabor_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_tripack_cmy_large"]["insns"], 3_750_000)
        self.assertLess(metrics["fx_halation_cine800t"]["insns"], 82_000_000)
        self.assertLess(metrics["fx_light_leak_dual"]["insns"], 14_000_000)
        self.assertLess(metrics["fx_glitch_bent_cmos"]["insns"], 23_000_000)


if __name__ == "__main__":
    unittest.main()
