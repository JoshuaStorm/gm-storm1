"""Automated ARMv7-A Unicorn performance budget regression tests."""
from __future__ import annotations

from pathlib import Path
import re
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

        # Full callbacks, including erase, telemetry, histogram and cache publication.
        hud = metrics["live_hud_720x480"]
        peak = metrics["live_peaking_720x480"]
        self.assertEqual(hud["sha256"], "8462e51f6e1ad615ffd5704748de105a8edecae6435e26d583939ade3d6a61c8")
        self.assertEqual(peak["sha256"], "f0b8ba0096ccd5d4c97fe7485570b0f0d5300e5dc0f9435aada6a10ecd761896")
        for frame in (hud, peak):
            self.assertEqual(frame["cleans"], 720 * 480 * 4 // 32)
        self.assertLess(hud["insns"], 1_250_000)
        self.assertLess(peak["insns"], 3_200_000)
        self.assertLess(hud["ms_cons"], 1000 / 60)
        self.assertLess(peak["ms_opt"], 1000 / 60)

        self.assertLess(metrics["lab_tape_sensor_echo_64x32"]["insns"], 3_200_000)
        self.assertGreater(metrics["workflow_mode_b17_l1_est"]["insns"], 720 * 480)
        self.assertLess(metrics["workflow_mode_b17_l1_est"]["insns"], 58_000_000)

        # Code-cave footprint ceiling: the IPC registration bridge stub sits at 0x0033fe40, so the
        # usable payload ceiling inside the 440 KiB CODE_CAVE is 450,112 B. Stage 7 adds the NV16
        # full-res still FX/GlitchRack adapters (~37 KiB); guard against growing into the bridge stub.
        self.assertLess(metrics["payload_size_bytes"]["bytes"], 450_000)

        # Tightened post-optimization regression ceilings (ARMv7-A instruction counts)
        self.assertLess(metrics["workflow_1btn_iso_dial_tick"]["insns"], 10_000)
        # 659k insns (< 0.85 ms @ 800 MHz) after adding Stage 4b live banner to gm1-ui-theme.
        self.assertLess(metrics["workflow_hud_render_720x480"]["insns"], 675_000)
        self.assertLess(metrics["workflow_isp_lut_upload_10x10x10"]["insns"], 50_000)
        self.assertLess(metrics["workflow_slider_preview_10_fast"]["insns"], 70_000)
        self.assertLess(metrics["workflow_slider_rebake_33_and_solve"]["insns"], 700_000)
        self.assertLess(metrics["workflow_mode_b_yuyv_720x480_est"]["insns"], 31_500_000)
        # Four-coprime tile anti-aliasing loads four luma (and dual chroma) tiles per
        # 16 pixels; ceilings retain the same live-view latency envelope for the 4× lower
        # periodic correlation.
        self.assertLess(metrics["grain_fast_hash_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_blue_noise_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_organic_halide_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_halide_coprime_large"]["insns"], 1_900_000)
        self.assertLess(metrics["grain_color_dye_cloud_large"]["insns"], 3_750_000)
        self.assertLess(metrics["grain_tabular_tgrain_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_print_scan_grain_large"]["insns"], 1_900_000)
        self.assertLess(metrics["grain_fuji_xtrans_small"]["insns"], 3_000_000)
        self.assertLess(metrics["grain_fuji_xtrans_large"]["insns"], 3_000_000)
        self.assertLess(metrics["grain_poisson_boolean_large"]["insns"], 1_900_000)
        self.assertLess(metrics["grain_aniso_gabor_large"]["insns"], 1_650_000)
        self.assertLess(metrics["grain_tripack_cmy_large"]["insns"], 3_750_000)
        self.assertLess(metrics["fx_halation_cine800t"]["insns"], 3_600_000)
        self.assertLess(metrics["fx_light_leak_dual"]["insns"], 14_000_000)
        self.assertLess(metrics["fx_glitch_bent_cmos"]["insns"], 2_400_000)

        # Stage 6 physical-silicon UI interaction latency budgets (722x480 32-bit VG_sRGBA_8888):
        # Target: NO user-facing UI interaction may exceed 100 ms (conservative 150 MIPS + L1/L2).
        ui_names = (
            "ui_stage6_open_qmenu",
            "ui_stage6_idle_poll",
            "ui_stage6_quick_scroll_cached",
            "ui_stage6_quick_scroll_uncached",
            "ui_stage6_debounced_isp_bake",
            "ui_stage6_quick_scroll_page_wrap",
            "ui_stage6_rapid_dial_burst_4x",
            "ui_stage6_slot_cycle_lr",
            "ui_stage6_open_lut_editor",
            "ui_stage6_edit_base_lut",
            "ui_stage6_editor_row_nav",
            "ui_stage6_edit_opacity",
            "ui_stage6_edit_contrast",
            "ui_stage6_apply_save_slot",
            "ui_stage6_tab_grade_to_fx",
            "ui_stage6_edit_grain_algo",
            "ui_stage6_edit_halation",
            "ui_stage6_edit_light_leak",
            "ui_stage6_edit_date_stamp",
            "ui_stage6_open_glitch_rack",
            "ui_stage6_edit_glitch_layer",
            "ui_stage6_glitch_back_to_quick",
            "ui_stage6_edit_ui_palette",
            "ui_stage6_editor_back_to_quick",
            "ui_stage6_close_qmenu_toggle",
            "ui_stage6_close_apply_pending",
            "ui_stage6_close_disp",
        )
        for ui_name in ui_names:
            self.assertIn(ui_name, metrics, f"Missing UI perf benchmark: {ui_name}")
            self.assertLess(
                metrics[ui_name]["ms_cons"],
                100.0,
                f"{ui_name} exceeded 100 ms conservative budget: {metrics[ui_name]['value']}",
            )
        self.assertLess(metrics["ui_stage6_idle_poll"]["ms_cons"], 0.5)

    def test_all_grain_algorithms_have_perf_benchmarks(self) -> None:
        """Guard: every non-Off GrainAlgorithm discriminant must be benchmarked in perf_bench.py."""
        grain_rs = (ROOT / "crates" / "gm1-lut" / "src" / "grain.rs").read_text(encoding="utf-8")
        m_enum = re.search(r"pub enum GrainAlgorithm\s*\{([^}]+)\}", grain_rs, re.S)
        self.assertIsNotNone(m_enum, "GrainAlgorithm enum not found in grain.rs")
        assert m_enum is not None
        algos = {
            int(v): name
            for name, v in re.findall(r"^\s*([A-Za-z0-9_]+)\s*=\s*(\d+)\s*,", m_enum.group(1), re.M)
            if int(v) != 0
        }
        bench_src = (ROOT / "tools" / "perf_bench.py").read_text(encoding="utf-8")
        m_cases = re.search(r"grain_cases\s*=\s*\[(.*?)\]", bench_src, re.S)
        self.assertIsNotNone(m_cases, "grain_cases not found in perf_bench.py")
        assert m_cases is not None
        benchmarked = {
            int(v) for v in re.findall(r'\("[^"]+",\s*(\d+),\s*\d+,\s*\d+\)', m_cases.group(1))
        }
        missing = {k: v for k, v in algos.items() if k not in benchmarked}
        self.assertEqual(
            missing,
            {},
            f"New GrainAlgorithm variants missing from tools/perf_bench.py grain_cases: {missing}",
        )


if __name__ == "__main__":
    unittest.main()
