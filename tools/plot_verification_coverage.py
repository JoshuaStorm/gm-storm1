#!/usr/bin/env python3
"""Generate time-series docs/media/verification_coverage.svg from notes/COVERAGE_LOG.json.

Zero external dependencies (pure Python stdlib). Plots all 3 verification layers over time:
  Layer 1: Host LLVM Line Coverage % by crate over commit history
  Layer 2: Unicorn ARMv7-A Reachability % over time by logical C-ABI hook group
  Layer 3: Formal Verification Code Coverage % over time (Lean 4 asm! proof matching,
           Lean 4 theorem-to-fn coverage %, and Anneal MIR target coverage %)
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import html
import json
from pathlib import Path
import re
import subprocess
import textwrap

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_COV_MD = ROOT / "docs" / "VERIFICATION_COVERAGE.md"
DEFAULT_LOG = ROOT / "notes" / "COVERAGE_LOG.json"
DEFAULT_OUT = ROOT / "docs" / "media" / "verification_coverage.svg"
DEFAULT_HW_MATRIX_OUT = ROOT / "docs" / "media" / "camera_hw_validation.svg"
DEFAULT_COSIM_TEST = ROOT / "tests" / "e2e" / "test_mn103_arm_cosim.py"
DEFAULT_RUST_COSIM_TEST = ROOT / "crates" / "gm1-cosim" / "tests" / "hardware_qualification.rs"
DEFAULT_HW_PROFILES = ROOT / "tools" / "cosim" / "hw_profiles.py"

# Camera Capability Validation Matrix (auto-generated into docs/media/camera_hw_validation.svg).
# Each entry:
#   (capability, sim_done, cosim_tests, hw_profile_symbols, physical_status, physical_label, missing_in_testing)
#   physical_status: "verified" | "partial" | "pending"
CAMERA_CAPABILITIES: list[tuple[str, bool, tuple[str, ...], tuple[str, ...], str, str, str]] = [
    (
        "Buttons, Dials & Stock Fallback",
        True,
        (
            "test_stage6_input_hook_real_am33_cpu",
            "test_full_gm1_dual_cpu_machine_all_buttons_cfg_and_stock_fallback",
            "test_qmenu_hold_repeat_and_close_release_never_leak_or_double_toggle",
        ),
        ("SHOOTING_MODE_PROFILES",),
        "verified",
        "Confirmed on GM1",
        "Stock 0x40214c94 key-consumer queue, multi-key chords, mid-menu mode-dial turns, & power-off / lens-retract sequence (Service-Mode '!' warning) unmodeled.",
    ),
    (
        "Live View HUD & Quick Menu (Q.MENU)",
        True,
        (
            "test_stage6_osd_draw_swap_flip_suppression_real_am33_cpu",
            "test_double_buffered_osd_flip_release_and_debounced_bake_cosim",
            "test_live_hud_disp_cycle_stock_yield_and_dial_passthrough",
        ),
        ("AVIO_MMIO_PROFILES",),
        "verified",
        "Confirmed on GM1",
        "Co-sim inspects ARM Plane 6 buffer directly; lacks a full 6-plane 0x9C01_6C00..6F00 AVIO scanout compositor (Video + Plane 6 RGBA + Plane 2/3 CLUT blend).",
    ),
    (
        "Exposure Modes (P / A / S / M) & Level",
        True,
        (
            "test_stage6_hud_real_panasonic_exposure_setters_am33",
            "test_stage6_hud_full_dual_cpu_pasm_exposure_edit_loop_cosim",
            "test_m_mode_constant_preview_default_on_am33",
            "test_stage6_hud_real_electronic_level_sensor_cosim",
        ),
        ("SHOOTING_MODE_PROFILES",),
        "verified",
        "Confirmed on GM1",
        "Bulb / long-shutter (>1 s) AE states, non-PASM dial modes (iA, Scene, Creative), & uncontacted manual (0 mm) lens hot-swap are not exercised in co-sim.",
    ),
    (
        "Film Recipes & Real-Time ISP Grading",
        True,
        ("test_p6_p7_all_6_styles_fx_glitch_editor_and_fuzz_playback_escape_cosim",),
        ("AVIO_MMIO_PROFILES",),
        "verified",
        "Confirmed on GM1",
        "Preview dE00 is checked against Python trilinear math, not bit-exact silicon YUV output captured from the DMC-GM1 9x9x9 hardware ISP ASIC.",
    ),
    (
        "SD Settings Save & Reboot Reload",
        True,
        (
            "test_stage4b_save_request_opens_cfg_wb_am33",
            "test_stage6_ui_save_publishes_storm1_cfg_and_save_request_cosim",
            "test_storm1_cfg_reload_preserves_osd1_and_flip_self_heals",
        ),
        ("MEMPROT_SILICON_DEFAULTS",),
        "verified",
        "Confirmed on GM1",
        "MN103 Stage 4a loads STORM1.CFG (512 B) only — STORM1_EXT.BIN & STORM1_TOOLS.BIN are not loaded on boot; FAT card-full / write-protect errors untested.",
    ),
    (
        "Clean Still Capture (4:3..ESHTR, RAW)",
        True,
        ("test_hw_profiles_stage5_all_6_capture_modes_cosim",),
        ("STAGE5_CAPTURE_PROFILES", "MEMPROT_SILICON_DEFAULTS"),
        "verified",
        "Confirmed on GM1",
        "Continuous burst drive (SH/H/M/L), auto-bracketing, self-timer, & concurrent .RW2 + JPEG SD card DMA write contention are unmodeled.",
    ),
    (
        "Still Photo FX (Grain, Glitch, Stamp)",
        True,
        (
            "test_stage5_end_to_end_am33_to_arm_still_grading_cosim",
            "test_stage5_uniphier_memprot_firewall_blocks_without_unlock_and_passes_with_am33_hook",
            "test_p2_stage5_zero_lag_bypass_when_fx_off_and_active_when_fx_on_cosim",
            "test_p2_stage5_format1_line_interleaved_yuv422_and_signed_chroma_cosim",
            "test_p2_stage5_pass1_4592_pool10_guard_and_no_blocking_rtos_calls_am33",
            "test_p2_stage5_hardware_ipi_preemption_reboot_cfg_and_multi_pass_shot_cosim",
            "test_p2_arm_gic_irq_fpexc_zero_vfp_guard_and_uitron_iwup_tslp_wakeup_cosim",
            "test_p2_stage5_16mp_arm_cycle_budget_fits_inside_am33_watchdog_cosim",
            "gic_irq_fpexc_zero_vfp_trap_negative_control_and_uitron_iwup_tslp_task1_wakeup",
            "true_16mp_4592x3448_time_coupled_watchdog_all_fx_and_timeout_negative_control",
            "uniphier_memprot_firewall_drops_locked_writes_and_passes_unlocked_capture",
        ),
        ("STAGE5_CAPTURE_PROFILES", "MEMPROT_SILICON_DEFAULTS"),
        "partial",
        "Reflash Ready",
        "GIC 0x9C01_3002 IRQ line & full uITRON TCB timer queue (0x1b2d4c -> 0x19a304) stubbed at iwup_tsk/os_tslp_ms; Task 27 JPEG bitstream undecoded; 16 MP Pass 1 Y-only when UV overlaps pool10.",
    ),
    (
        "Live Histogram Layering & Splash",
        True,
        (
            "test_p3_startup_splash_gate_and_instant_dismiss_cosim",
            "test_hw_profiles_pasm_modes_avio_histogram_and_playback_cosim",
            "test_p2_official_ec0c_lcd_histogram_hide_and_real_vsync_isr_am33",
            "test_p2_parent_60hz_osd_loop_dirty_and_idle_frames_zero_flicker_am33",
            "uniphier_128b_l2_monitor_catches_sub128b_flush_and_l2_false_sharing",
            "parent_60hz_osd_loop_reproduces_8cb0823_flicker_and_proves_zero_flicker_across_all_modes",
        ),
        ("AVIO_MMIO_PROFILES", "AVIO_HISTO_ENABLE_BIT"),
        "partial",
        "Reflash Ready",
        "Cold-boot dual-CPU race (MN103 enables Live View before ARM draws Splash frame 0) lacks timeline model & pre-splash blanking; 0x7bd5c17c zero-flicker Plane-2 hide awaits GM1 flash.",
    ),
    (
        "Autofocus Box & Capacitive Touch",
        True,
        (
            "test_hw_profiles_af_focus_box_cosim",
            "test_hw_profiles_capacitive_touch_cosim",
        ),
        ("AF_BOX_SILICON_FIXTURE",),
        "pending",
        "Unwired on MN103",
        "ARM TouchPoint hitbox runs in Unicorn, but no MN103 touch ISR hook or MN103 -> SDRAM AF-box telemetry mirror exists in firmware yet.",
    ),
    (
        "Video Recording Passthrough",
        True,
        ("test_hw_profiles_video_recording_cosim",),
        ("AVIO_MMIO_PROFILES", "AVIO_VIDEO_ENABLE_BIT"),
        "pending",
        "Unwired in Movie",
        "gm1_video_hook runs standalone in Unicorn only — not hooked into MN103/ARM movie_pool1 pipeline; 1080p60 frame/audio drop budgets untested.",
    ),
    (
        "Live View Spatial FX Preview Tap",
        True,
        (),
        (),
        "pending",
        "Sim Only",
        "Host gm1-sim only — no firmware tap on the 0x7bce2d01 live viewfinder video ring, so Date Stamp / Grain / GlitchRack do not appear in Live View preview.",
    ),
]

HW_MATRIX_MISSING_WRAP_COLS = 66
HW_MATRIX_MAX_MISSING_LINES = 3


def compute_camera_hw_matrix(
    cosim_test_path: Path = DEFAULT_COSIM_TEST,
    hw_profiles_path: Path = DEFAULT_HW_PROFILES,
    rust_cosim_test_path: Path = DEFAULT_RUST_COSIM_TEST,
) -> list[dict]:
    """Compute live camera capability validation tiers & documented testing gaps."""
    cosim_src = cosim_test_path.read_text(encoding="utf-8") if cosim_test_path.is_file() else ""
    found_tests = set(re.findall(r"^\s*def\s+(test_[a-zA-Z0-9_]+)\s*\(", cosim_src, re.M))
    if rust_cosim_test_path.is_file():
        rust_src = rust_cosim_test_path.read_text(encoding="utf-8")
        found_tests.update(re.findall(r"#\[test\]\s*fn\s+([a-zA-Z0-9_]+)\s*\(", rust_src))
    hw_src = hw_profiles_path.read_text(encoding="utf-8") if hw_profiles_path.is_file() else ""
    rows: list[dict] = []
    for name, sim_done, cosim_tests, hw_syms, phys_status, phys_label, missing_gap in CAMERA_CAPABILITIES:
        missing_tests = tuple(t for t in cosim_tests if t not in found_tests)
        cosim_ok = bool(cosim_tests) and not missing_tests
        hw_ok = bool(hw_syms) and all(sym in hw_src for sym in hw_syms)
        wrapped_gap = tuple(
            textwrap.wrap(
                missing_gap,
                width=HW_MATRIX_MISSING_WRAP_COLS,
                break_long_words=False,
                break_on_hyphens=False,
            )
        )
        rows.append(
            {
                "name": name,
                "sim": sim_done,
                "cosim": cosim_ok,
                "cosim_expected": len(cosim_tests),
                "cosim_count": sum(1 for t in cosim_tests if t in found_tests),
                "missing_cosim_tests": missing_tests,
                "hw_capture": hw_ok,
                "physical_status": phys_status,
                "physical_label": phys_label,
                "missing_in_testing": missing_gap,
                "missing_lines": wrapped_gap,
            }
        )
    return rows


def render_hw_validation_svg(rows: list[dict] | None = None) -> str:
    """Render Camera Capability Validation & Testing Blind-Spot Matrix SVG."""
    if rows is None:
        rows = compute_camera_hw_matrix()
    w = 1140.0
    row_h = 56.0
    header_y = 74.0
    table_y = header_y + 32.0
    h = table_y + len(rows) * row_h + 24.0

    hw_cap_n = sum(1 for r in rows if r["hw_capture"])
    cosim_n = sum(1 for r in rows if r["cosim"])
    phys_n = sum(1 for r in rows if r["physical_status"] == "verified")
    total_n = len(rows)

    col_cap = 36.0
    col_sim = 310.0
    col_cosim = 386.0
    col_hw = 472.0
    col_phys = 576.0
    divider_x = 644.0
    col_gap = 656.0

    def pill(cx: float, cy: float, width: float, bg: str, border: str, fg: str, text: str) -> str:
        x = cx - width / 2.0
        y = cy - 11.0
        return (
            f'<rect x="{x:.1f}" y="{y:.1f}" width="{width:.1f}" height="22" rx="11" '
            f'fill="{bg}" stroke="{border}" stroke-width="1"/>'
            f'<text x="{cx:.1f}" y="{cy + 3.8:.1f}" fill="{fg}" font-size="10" '
            f'font-weight="600" text-anchor="middle">{html.escape(text)}</text>'
        )

    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {int(w)} {int(h)}" '
        f'width="{int(w)}" height="{int(h)}" '
        f'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
        f'<rect width="{int(w)}" height="{int(h)}" rx="12" fill="#0d1117"/>',
        '<text x="24" y="33" fill="#f0f6fc" font-size="17.5" font-weight="700">'
        'GM-STORM1 Camera Validation Matrix &amp; Known Testing Blind Spots</text>',
        '<text x="24" y="53" fill="#8b949e" font-size="11.2">'
        'Auto-generated · Tracks verified tiers AND concrete unmodeled hardware/co-sim gaps '
        '(roadmap in docs/VERIFICATION_COVERAGE.md)</text>',
        f'<text x="{w - 24:.0f}" y="34" fill="#e3b341" font-size="11.5" font-weight="600" '
        f'text-anchor="end">{phys_n}/{total_n} On GM1 · {cosim_n}/{total_n} Co-Sim · '
        f'{hw_cap_n}/{total_n} USB-Dumped · {total_n}/{total_n} Gaps Tracked</text>',
        f'<rect x="24" y="{header_y - 8:.1f}" width="{w - 48:.1f}" '
        f'height="{h - header_y - 8:.1f}" rx="8" fill="#161b22" stroke="#30363d" stroke-width="1"/>',
        f'<rect x="25" y="{header_y - 7:.1f}" width="{w - 50:.1f}" height="31" rx="7" fill="#1c2128"/>',
        f'<line x1="24" y1="{table_y - 8:.1f}" x2="{w - 24:.1f}" y2="{table_y - 8:.1f}" '
        f'stroke="#30363d" stroke-width="1"/>',
        f'<line x1="{divider_x:.1f}" y1="{header_y - 7:.1f}" x2="{divider_x:.1f}" '
        f'y2="{h - 17:.1f}" stroke="#30363d" stroke-width="1"/>',
        f'<text x="{col_cap:.1f}" y="{header_y + 12:.1f}" fill="#8b949e" font-size="10.5" font-weight="700">'
        'CAMERA CAPABILITY</text>',
        f'<text x="{col_sim:.1f}" y="{header_y + 12:.1f}" fill="#8b949e" font-size="10.5" font-weight="700" '
        'text-anchor="middle">SIM</text>',
        f'<text x="{col_cosim:.1f}" y="{header_y + 12:.1f}" fill="#8b949e" font-size="10.5" font-weight="700" '
        'text-anchor="middle">CO-SIM</text>',
        f'<text x="{col_hw:.1f}" y="{header_y + 12:.1f}" fill="#8b949e" font-size="10.5" font-weight="700" '
        'text-anchor="middle">USB DUMP</text>',
        f'<text x="{col_phys:.1f}" y="{header_y + 12:.1f}" fill="#8b949e" font-size="10.5" font-weight="700" '
        'text-anchor="middle">PHYSICAL GM1</text>',
        f'<text x="{col_gap:.1f}" y="{header_y + 12:.1f}" fill="#e3b341" font-size="10.5" font-weight="700">'
        'WHAT IS MISSING IN TESTING (UNMODELED GAPS &amp; NEXT TARGETS)</text>',
    ]

    for idx, row in enumerate(rows):
        ry = table_y + idx * row_h
        cy = ry + row_h / 2.0 - 7.0
        if idx % 2 == 1:
            parts.append(
                f'<rect x="25" y="{ry - 7:.1f}" width="{w - 50:.1f}" height="{row_h:.1f}" fill="#131820"/>'
            )
        if idx > 0:
            parts.append(
                f'<line x1="25" y1="{ry - 7:.1f}" x2="{w - 25:.1f}" y2="{ry - 7:.1f}" '
                f'stroke="#21262d" stroke-width="0.8"/>'
            )
        parts.append(
            f'<text x="{col_cap:.1f}" y="{cy + 4:.1f}" fill="#e6edf3" font-size="11.3" font-weight="600">'
            f'{html.escape(row["name"])}</text>'
        )
        parts.append(
            pill(col_sim, cy, 52, "#12261e", "#238636", "#3fb950", "E2E")
            if row["sim"]
            else pill(col_sim, cy, 52, "#21262d", "#30363d", "#8b949e", "None")
        )
        if row["cosim"]:
            n_t = row["cosim_count"]
            lbl = f"{n_t} test" if n_t == 1 else f"{n_t} tests"
            parts.append(pill(col_cosim, cy, 74, "#12261e", "#238636", "#3fb950", lbl))
        else:
            parts.append(pill(col_cosim, cy, 74, "#2c2210", "#9e6a03", "#e3b341", "No Co-Sim"))
        if row["hw_capture"]:
            parts.append(pill(col_hw, cy, 76, "#0f2438", "#1f6feb", "#58a6ff", "HW Dump"))
        else:
            parts.append(pill(col_hw, cy, 76, "#21262d", "#30363d", "#8b949e", "No Dump"))
        ps = row["physical_status"]
        pl = row["physical_label"]
        if ps == "verified":
            parts.append(pill(col_phys, cy, 112, "#12261e", "#238636", "#3fb950", pl))
        elif ps == "partial":
            parts.append(pill(col_phys, cy, 112, "#2c2210", "#9e6a03", "#e3b341", pl))
        else:
            parts.append(pill(col_phys, cy, 112, "#2d1619", "#8b2c32", "#ff7b72", pl))

        lines = row["missing_lines"]
        line_step = 13.5
        start_y = cy + 3.5 - ((len(lines) - 1) * line_step) / 2.0
        for li, line in enumerate(lines):
            parts.append(
                f'<text x="{col_gap:.1f}" y="{start_y + li * line_step:.1f}" '
                f'fill="#c9d1d9" font-size="10.2">{html.escape(line)}</text>'
            )

    parts.append("</svg>\n")
    return "\n".join(parts)


HOOK_GROUPS: list[tuple[str, str, tuple[str, ...]]] = [
    (
        "FX & Grain Hooks",
        "#ff7b72",
        (
            "gm1_apply_grain_yuyv",
            "gm1_apply_halation_yuyv",
            "gm1_apply_light_leak_yuyv",
            "gm1_apply_glitch_rack_yuyv",
            "gm1_apply_date_stamp_yuyv",
            "gm1_apply_retro_dither_yuyv",
        ),
    ),
    (
        "Capture & LUT Hooks",
        "#58a6ff",
        (
            "gm1_capture_frame",
            "gm1_process_yuv_capture",
            "gm1_process_still_frame_yuyv",
            "gm1_apply_mode_b17_yuyv",
            "gm1_load_lut_file_bytes",
            "gm1_upload_identity_isp_lut",
            "gm1_hook_pre_jpeg_yuv",
        ),
    ),
    (
        "UI & Live-View Hooks",
        "#3fb950",
        (
            "gm1_live_frame",
            "gm1_preview_frame",
            "gm1_render_osd_frame",
            "gm1_render_focus_peaking_osd",
            "gm1_on_input_event",
            "gm1_hook_touch_hitbox",
            "gm1_tick_live_view",
            "gm1_slider_preview_10",
            "gm1_benchmark_slider_rebake",
        ),
    ),
    (
        "Boot & Storage Hooks",
        "#d2a8ff",
        (
            "gm1_storm1_entry",
            "gm1_cold_start",
            "gm1_clean_dcache_range",
            "gm1_config_io",
            "gm1_load_config_bytes",
            "gm1_save_config_bytes",
            "gm1_save_slot",
            "gm1_restore_slot",
            "gm1_bracket",
        ),
    ),
]


def parse_coverage_markdown(text: str, timestamp: str, sha: str) -> dict:
    """Parse one docs/VERIFICATION_COVERAGE.md snapshot into a JSON-serializable record."""
    crates: dict[str, float] = {}
    for m in re.finditer(
        r"^\|\s*`(gm1-[^`]+)`\s*\|\s*\d+/\d+\s*\(\*\*([0-9.]+)%\*\*\)",
        text,
        re.M,
    ):
        crates[m.group(1)] = float(m.group(2))

    hooks: dict[str, float] = {}
    for m in re.finditer(
        r"^\|\s*`(gm1_[^`]+)`\s*\|\s*\d+/\d+\s*\|\s*\*\*([0-9.]+)%\*\*\s*\|",
        text,
        re.M,
    ):
        hooks[m.group(1)] = float(m.group(2))

    hook_groups: dict[str, float] = {}
    for gname, _color, members in HOOK_GROUPS:
        vals = [hooks[h] for h in members if h in hooks]
        if vals:
            hook_groups[gname] = round(sum(vals) / len(vals), 1)

    m_uni_insn = re.search(
        r"`gm1_\*` instructions in reached ARM blocks:\s*\*\*\d+/\d+\s*\(([0-9.]+)%\)\*\*",
        text,
    )
    if not m_uni_insn:
        m_uni_insn = re.search(
            r"Unicorn ARMv7-A Bare-Metal Reachability:\*\*\s*\d+/\d+[^(]*\(([0-9.]+)%\)",
            text,
        )
    uni_insn_pct = float(m_uni_insn.group(1)) if m_uni_insn else 0.0

    # Layer 3 formal proof matching & coverage percentages
    no_std_fns = sum(
        int(x)
        for x in re.findall(
            r"^\|\s*`gm1-(?:hal|lut|ui-core|ui-theme|firmware)`\s*\|\s*(\d+)\s*\|",
            text,
            re.M,
        )
    )
    m_lean_thms = re.search(r"Lean 4 `bv_decide`[^:]*:\*\*\s*(\d+)", text)
    lean_thms = int(m_lean_thms.group(1)) if m_lean_thms else 0

    m_a1 = re.search(r"Anneal MIR Profile v1[^:]*:\*\*\s*(\d+)", text)
    m_a2 = re.search(r"Anneal MIR Profile v2[^:]*:\*\*\s*(\d+)", text)
    anneal_total = (int(m_a1.group(1)) if m_a1 else 0) + (int(m_a2.group(1)) if m_a2 else 0)

    asm_rows = re.findall(
        r"^\|\s*`(crates/[^`]+)`\s*\|\s*`[^`]+`\s*\|\s*([^|]+)\|",
        text,
        re.M,
    )
    asm_total = len(asm_rows)
    asm_lean = sum(1 for _, status in asm_rows if ".lean" in status)
    lut_asm_rows = [(f, s) for f, s in asm_rows if "gm1-lut" in f]
    lut_asm_lean = sum(1 for _, s in lut_asm_rows if ".lean" in s)

    asm_lean_pct = round(asm_lean * 100.0 / asm_total, 1) if asm_total else 0.0
    lut_asm_lean_pct = round(lut_asm_lean * 100.0 / len(lut_asm_rows), 1) if lut_asm_rows else 0.0
    lean_fn_pct = round(lean_thms * 100.0 / no_std_fns, 1) if no_std_fns else 0.0
    anneal_fn_pct = round(anneal_total * 100.0 / no_std_fns, 1) if no_std_fns else 0.0

    return {
        "timestamp": timestamp,
        "sha": sha,
        "layer1_crates": crates,
        "layer2_hook_groups": hook_groups,
        "layer2_overall_insn_pct": uni_insn_pct,
        "layer3_formal_pct": {
            "gm1-lut NEON asm! Lean %": lut_asm_lean_pct,
            "All Firmware asm! Lean %": asm_lean_pct,
            "Lean Proofs / no_std fn %": lean_fn_pct,
            "Anneal MIR / no_std fn %": anneal_fn_pct,
        },
        "layer3_counts": {
            "lean_thms": lean_thms,
            "anneal_total": anneal_total,
            "asm_lean": asm_lean,
            "asm_total": asm_total,
            "no_std_fns": no_std_fns,
        },
    }


def seed_log_from_git(log_path: Path) -> list[dict]:
    """Seed notes/COVERAGE_LOG.json from all historical git commits of VERIFICATION_COVERAGE.md."""
    raw = subprocess.check_output(
        [
            "git",
            "log",
            "--reverse",
            "--format=%H|%ad",
            "--date=format:%Y-%m-%d %H:%M",
            "--",
            "docs/VERIFICATION_COVERAGE.md",
        ],
        cwd=ROOT,
        text=True,
    ).strip()
    records: list[dict] = []
    for line in raw.splitlines():
        if not line.strip():
            continue
        sha, ts = line.split("|", 1)
        md = subprocess.check_output(
            ["git", "show", f"{sha}:docs/VERIFICATION_COVERAGE.md"],
            cwd=ROOT,
            text=True,
        )
        rec = parse_coverage_markdown(md, ts, sha[:7])
        if rec["layer1_crates"]:
            records.append(rec)
    log_path.parent.mkdir(parents=True, exist_ok=True)
    log_path.write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8")
    return records


def append_current_snapshot(cov_md: Path, log_path: Path) -> list[dict]:
    records = json.loads(log_path.read_text(encoding="utf-8")) if log_path.exists() else []
    try:
        sha = subprocess.check_output(
            ["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, text=True
        ).strip()
    except Exception:
        sha = "worktree"
    ts = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M")
    cur = parse_coverage_markdown(cov_md.read_text(encoding="utf-8"), ts, sha)

    # Only append if metrics actually changed from the latest logged entry
    if records:
        last = records[-1]
        same = (
            last.get("layer1_crates") == cur["layer1_crates"]
            and last.get("layer2_hook_groups") == cur["layer2_hook_groups"]
            and last.get("layer2_overall_insn_pct") == cur["layer2_overall_insn_pct"]
            and last.get("layer3_formal_pct") == cur["layer3_formal_pct"]
        )
        if same:
            return records
    records.append(cur)
    log_path.write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8")
    return records


def _render_timeseries_panel(
    *,
    x0: float,
    y0: float,
    w: float,
    h: float,
    title: str,
    subtitle: str,
    records: list[dict],
    series: list[tuple[str, str, list[tuple[int, float]], bool]],
    y_ticks: list[float],
) -> list[str]:
    pad_l, pad_r, pad_t, pad_b = 54.0, 295.0, 42.0, 34.0
    px0, py0 = x0 + pad_l, y0 + pad_t
    pw, ph = w - pad_l - pad_r, h - pad_t - pad_b
    n = len(records)
    y_min, y_max = y_ticks[0], y_ticks[-1]

    def map_x(idx: int) -> float:
        if n <= 1:
            return px0
        return px0 + (idx / (n - 1)) * pw

    def map_y(val: float) -> float:
        clamped = max(y_min, min(y_max, val))
        t = (clamped - y_min) / (y_max - y_min)
        return py0 + ph - t * ph

    out: list[str] = [
        f'<rect x="{x0:.1f}" y="{y0:.1f}" width="{w:.1f}" height="{h:.1f}" '
        f'rx="10" fill="#161b22" stroke="#30363d" stroke-width="1"/>',
        f'<text x="{x0 + 16:.1f}" y="{y0 + 23:.1f}" fill="#f0f6fc" '
        f'font-size="13.5" font-weight="600">{html.escape(title)}</text>',
        f'<text x="{x0 + w - 16:.1f}" y="{y0 + 23:.1f}" fill="#8b949e" '
        f'font-size="11" text-anchor="end">{html.escape(subtitle)}</text>',
    ]

    for tv in y_ticks:
        yy = map_y(tv)
        out.append(
            f'<line x1="{px0:.1f}" y1="{yy:.1f}" x2="{px0 + pw:.1f}" y2="{yy:.1f}" '
            f'stroke="#21262d" stroke-width="1"/>'
        )
        out.append(
            f'<text x="{px0 - 8:.1f}" y="{yy + 3.5:.1f}" fill="#8b949e" '
            f'font-size="10.2" text-anchor="end">{tv:g}%</text>'
        )

    # X-axis date ticks
    if n > 1:
        tick_indices = sorted({0, n // 4, n // 2, (3 * n) // 4, n - 1})
        for ti in tick_indices:
            xx = map_x(ti)
            date_lbl = records[ti]["timestamp"][5:10]
            out.append(
                f'<line x1="{xx:.1f}" y1="{py0 + ph:.1f}" x2="{xx:.1f}" y2="{py0 + ph + 4:.1f}" '
                f'stroke="#30363d" stroke-width="1"/>'
            )
            out.append(
                f'<text x="{xx:.1f}" y="{py0 + ph + 17:.1f}" fill="#6e7681" '
                f'font-size="10" text-anchor="middle">{date_lbl}</text>'
            )

    # Series lines + markers
    for label, color, pts, dashed in series:
        if not pts:
            continue
        coords = [(map_x(i), map_y(v)) for i, v in pts]
        dash_attr = ' stroke-dasharray="5,3"' if dashed else ""
        if len(coords) >= 2:
            path_d = "M " + " L ".join(f"{cx:.1f},{cy:.1f}" for cx, cy in coords)
            out.append(
                f'<path d="{path_d}" fill="none" stroke="{color}" stroke-width="2.1" '
                f'stroke-linejoin="round" stroke-linecap="round"{dash_attr}/>'
            )
        for cx, cy in coords:
            out.append(
                f'<circle cx="{cx:.1f}" cy="{cy:.1f}" r="2.4" fill="{color}" '
                f'stroke="#0d1117" stroke-width="0.9"/>'
            )
        lx, ly = coords[-1]
        out.append(
            f'<circle cx="{lx:.1f}" cy="{ly:.1f}" r="3.6" fill="{color}" '
            f'stroke="#0d1117" stroke-width="1.3"/>'
        )

    # Right-side clean legend column
    leg_x = px0 + pw + 18.0
    step = min(28.0, (ph - 4.0) / max(1, len(series)))
    for idx, (label, color, pts, dashed) in enumerate(series):
        ly = py0 + 12.0 + idx * step
        if pts:
            first_v, last_v = pts[0][1], pts[-1][1]
            delta = last_v - first_v
            delta_s = f" ({delta:+.1f}%)" if abs(delta) >= 0.5 else ""
            val_s = f"{last_v:.1f}%{delta_s}"
        else:
            val_s = "n/a"
        if dashed:
            out.append(
                f'<line x1="{leg_x:.1f}" y1="{ly - 3:.1f}" x2="{leg_x + 12:.1f}" y2="{ly - 3:.1f}" '
                f'stroke="{color}" stroke-width="2" stroke-dasharray="3,2"/>'
            )
        else:
            out.append(
                f'<rect x="{leg_x:.1f}" y="{ly - 7:.1f}" width="10" height="8" rx="2" fill="{color}"/>'
            )
        out.append(
            f'<text x="{leg_x + 16:.1f}" y="{ly:.1f}" fill="#c9d1d9" font-size="10.2">'
            f'{html.escape(label)}</text>'
        )
        out.append(
            f'<text x="{x0 + w - 14:.1f}" y="{ly:.1f}" fill="{color}" font-size="10.2" '
            f'font-weight="600" text-anchor="end">{html.escape(val_s)}</text>'
        )

    return out


def render_svg(records: list[dict]) -> str:
    if not records:
        raise ValueError("No coverage snapshots found in COVERAGE_LOG.json")

    w, h = 1140.0, 774.0
    pw, ph = 1092.0, 214.0
    gap = 14.0
    x0 = 24.0
    y1 = 72.0
    y2 = y1 + ph + gap
    y3 = y2 + ph + gap

    start_date = records[0]["timestamp"][:10]
    end_date = records[-1]["timestamp"][:10]
    latest_sha = records[-1]["sha"]
    l3_latest = records[-1].get("layer3_counts", {})

    def series_from(section: str, key: str) -> list[tuple[int, float]]:
        return [
            (i, float(r[section][key]))
            for i, r in enumerate(records)
            if key in r.get(section, {})
        ]

    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {int(w)} {int(h)}" '
        f'width="{int(w)}" height="{int(h)}" '
        f'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
        f'<rect width="{int(w)}" height="{int(h)}" rx="12" fill="#0d1117"/>',
        '<text x="24" y="34" fill="#f0f6fc" font-size="18" font-weight="700">'
        'GM-STORM1 3-Layer Verification &amp; Coverage History</text>',
        f'<text x="24" y="54" fill="#8b949e" font-size="11.5">'
        f'Auto-generated from notes/COVERAGE_LOG.json · {len(records)} snapshots ({start_date} → {end_date}) · '
        f'Layer 1 Host LLVM → Layer 2 Unicorn ARMv7-A → Layer 3 Formal Proof Coverage</text>',
        f'<text x="{w - 24:.0f}" y="36" fill="#3fb950" font-size="12" font-weight="600" '
        f'text-anchor="end">Latest `{html.escape(latest_sha)}` · '
        f'{l3_latest.get("asm_lean", 0)}/{l3_latest.get("asm_total", 0)} asm! Lean-matched · '
        f'{l3_latest.get("lean_thms", 0)} Lean thms</text>',
    ]

    # Layer 1: Host LLVM Line Coverage % over time by crate
    parts.extend(
        _render_timeseries_panel(
            x0=x0,
            y0=y1,
            w=pw,
            h=ph,
            title="Layer 1: Host LLVM Line Coverage by Crate (%)",
            subtitle="Time vs. Line Coverage % · higher is better",
            records=records,
            y_ticks=[0, 25, 50, 75, 100],
            series=[
                ("gm1-lut", "#3fb950", series_from("layer1_crates", "gm1-lut"), False),
                ("gm1-ui-core", "#58a6ff", series_from("layer1_crates", "gm1-ui-core"), False),
                ("gm1-ui-theme", "#d2a8ff", series_from("layer1_crates", "gm1-ui-theme"), False),
                ("gm1-firmware", "#f0883e", series_from("layer1_crates", "gm1-firmware"), False),
                ("gm1-sim (incl. GUI)", "#8b949e", series_from("layer1_crates", "gm1-sim"), True),
            ],
        )
    )

    # Layer 2: Unicorn ARMv7-A Reachability % over time by logical C-ABI hook group
    overall_uni = [
        (i, float(r["layer2_overall_insn_pct"]))
        for i, r in enumerate(records)
        if r.get("layer2_overall_insn_pct", 0) > 0
    ]
    l2_series = [
        (gname, color, series_from("layer2_hook_groups", gname), False)
        for gname, color, _ in HOOK_GROUPS
    ]
    l2_series.append(("All gm1_* ARM Insns", "#8b949e", overall_uni, True))
    parts.extend(
        _render_timeseries_panel(
            x0=x0,
            y0=y2,
            w=pw,
            h=ph,
            title="Layer 2: Unicorn ARMv7-A Bare-Metal Reachability by Hook Group (%)",
            subtitle="Time vs. % reached across exported C-ABI hooks",
            records=records,
            y_ticks=[0, 25, 50, 75, 100],
            series=l2_series,
        )
    )

    # Layer 3: Formal Verification Code Coverage % over time (Lean 4 proof matching + Anneal)
    parts.extend(
        _render_timeseries_panel(
            x0=x0,
            y0=y3,
            w=pw,
            h=ph,
            title="Layer 3: Formal Proof Code Coverage (%)",
            subtitle="Time vs. % code covered by Lean 4 proof matching & Anneal MIR",
            records=records,
            y_ticks=[0, 25, 50, 75, 100],
            series=[
                (
                    "gm1-lut NEON asm! Lean %",
                    "#a371f7",
                    series_from("layer3_formal_pct", "gm1-lut NEON asm! Lean %"),
                    False,
                ),
                (
                    "All Firmware asm! Lean %",
                    "#58a6ff",
                    series_from("layer3_formal_pct", "All Firmware asm! Lean %"),
                    False,
                ),
                (
                    "Lean Proofs / no_std fn %",
                    "#3fb950",
                    series_from("layer3_formal_pct", "Lean Proofs / no_std fn %"),
                    False,
                ),
                (
                    "Anneal MIR / no_std fn %",
                    "#f0883e",
                    series_from("layer3_formal_pct", "Anneal MIR / no_std fn %"),
                    True,
                ),
            ],
        )
    )

    parts.append("</svg>\n")
    return "\n".join(parts)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Render 3-Layer Verification & Coverage History SVG + Camera HW Matrix SVG")
    ap.add_argument("--cov", type=Path, default=DEFAULT_COV_MD, help="VERIFICATION_COVERAGE.md path")
    ap.add_argument("--log", type=Path, default=DEFAULT_LOG, help="COVERAGE_LOG.json path")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Output coverage SVG path")
    ap.add_argument("--hw-out", type=Path, default=DEFAULT_HW_MATRIX_OUT, help="Output camera HW validation matrix SVG path")
    ap.add_argument("--seed-from-git", action="store_true", help="Rebuild COVERAGE_LOG.json from git history")
    args = ap.parse_args(argv)

    if args.seed_from_git or not args.log.exists():
        records = seed_log_from_git(args.log)
    else:
        records = append_current_snapshot(args.cov, args.log)

    svg = render_svg(records)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(svg, encoding="utf-8")
    print(f"[plot_verification_coverage] Wrote {args.out} ({len(records)} snapshots, {len(svg):,} B)")

    hw_svg = render_hw_validation_svg()
    args.hw_out.parent.mkdir(parents=True, exist_ok=True)
    args.hw_out.write_text(hw_svg, encoding="utf-8")
    print(f"[plot_verification_coverage] Wrote {args.hw_out} ({len(CAMERA_CAPABILITIES)} capabilities, {len(hw_svg):,} B)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
