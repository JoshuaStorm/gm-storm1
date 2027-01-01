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

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_COV_MD = ROOT / "docs" / "VERIFICATION_COVERAGE.md"
DEFAULT_LOG = ROOT / "notes" / "COVERAGE_LOG.json"
DEFAULT_OUT = ROOT / "docs" / "media" / "verification_coverage.svg"

DEFAULT_COSIM_TEST = ROOT / "tests" / "e2e" / "test_mn103_arm_cosim.py"

# Layer 4: Per-subsystem DMC-GM1 Hardware Co-Sim Coverage targets.
# Each tuple: (subsystem_label, color, target_test_count, matching_test_prefixes)
COSIM_SUBSYSTEMS: list[tuple[str, str, int, tuple[str, ...]]] = [
    (
        "GPIO & Buttons",
        "#3fb950",
        4,
        (
            "test_stage6_input_hook_real_am33_cpu",
            "test_full_gm1_dual_cpu_machine_all_buttons_cfg_and_stock_fallback",
            "test_qmenu_hold_repeat_and_close_release_never_leak_or_double_toggle",
            "test_live_hud_disp_cycle_stock_yield_and_dial_passthrough",
        ),
    ),
    (
        "AVIO OSD & Histogram",
        "#58a6ff",
        5,
        (
            "test_stage6_osd_draw_swap_flip_suppression_real_am33_cpu",
            "test_double_buffered_osd_flip_release_and_debounced_bake_cosim",
            "test_osd_swap_skip_bypasses_layer1_histogram",
            "test_hw_profiles_pasm_modes_avio_histogram_and_playback_cosim",
            "test_p3_startup_splash_gate_and_instant_dismiss_cosim",
        ),
    ),
    (
        "P/A/S/M Exposure & Level",
        "#d2a8ff",
        5,
        (
            "test_stage6_hud_real_panasonic_exposure_setters_am33",
            "test_stage6_hud_full_dual_cpu_pasm_exposure_edit_loop_cosim",
            "test_m_mode_constant_preview_default_on_am33",
            "test_stage6_m_mode_real_0x700fc718_exposure_preview_tint_cosim",
            "test_stage6_hud_real_electronic_level_sensor_cosim",
        ),
    ),
    (
        "Stage 5 Still Matrix",
        "#f0883e",
        4,
        (
            "test_stage5_mn103_to_arm_nv16_format_u16_and_l2_isolation_am33",
            "test_stage5_end_to_end_am33_to_arm_still_grading_cosim",
            "test_hw_profiles_stage5_all_6_capture_modes_cosim",
            "test_stage5_armv7_perf_budget_y_plane_fx",
        ),
    ),
    (
        "Cache & Memprot Firewall",
        "#ff7b72",
        3,
        (
            "test_post_l2_dcimvac_ordering_and_shutter_passthrough_while_open",
            "test_stage5_uniphier_memprot_firewall_blocks_without_unlock_and_passes_with_am33_hook",
            "test_zero_visual_snow_idle_and_a8i8_clut_palette_guard_cosim",
        ),
    ),
    (
        "SD Config & ISP LUTs",
        "#39c5cf",
        4,
        (
            "test_stage4b_save_request_opens_cfg_wb_am33",
            "test_stage6_ui_save_publishes_storm1_cfg_and_save_request_cosim",
            "test_storm1_cfg_reload_preserves_osd1_and_flip_self_heals",
            "test_p6_p7_all_6_styles_fx_glitch_editor_and_fuzz_playback_escape_cosim",
        ),
    ),
    (
        "AF Focus Box & Touch",
        "#e3b341",
        2,
        (
            "test_hw_profiles_af_focus_box_cosim",
            "test_hw_profiles_capacitive_touch_cosim",
        ),
    ),
    (
        "Video / Movie Pipeline",
        "#a371f7",
        2,
        (
            "test_hw_profiles_pasm_modes_avio_histogram_and_playback_cosim",
            "test_hw_profiles_video_recording_cosim",
        ),
    ),
]


def compute_cosim_subsystem_coverage(cosim_test_path: Path = DEFAULT_COSIM_TEST) -> list[dict]:
    """Scan `tests/e2e/test_mn103_arm_cosim.py` to compute live per-subsystem co-sim coverage."""
    found: set[str] = set()
    if cosim_test_path.is_file():
        src = cosim_test_path.read_text(encoding="utf-8")
        found = set(re.findall(r"^\s*def\s+(test_[a-zA-Z0-9_]+)\s*\(", src, re.M))
    rows: list[dict] = []
    for label, color, target, members in COSIM_SUBSYSTEMS:
        covered = sum(1 for m in members if m in found)
        pct = round(min(100.0, covered * 100.0 / max(1, target)), 1)
        rows.append(
            {
                "name": label,
                "color": color,
                "covered": covered,
                "target": target,
                "pct": pct,
            }
        )
    return rows


def _render_cosim_subsystem_panel(
    *,
    x0: float,
    y0: float,
    w: float,
    h: float,
    subsystems: list[dict],
) -> list[str]:
    total_cov = sum(s["covered"] for s in subsystems)
    total_tgt = sum(s["target"] for s in subsystems)
    overall = round(total_cov * 100.0 / max(1, total_tgt), 1)
    out = [
        f'<rect x="{x0:.1f}" y="{y0:.1f}" width="{w:.1f}" height="{h:.1f}" rx="8" '
        f'fill="#161b22" stroke="#30363d" stroke-width="1"/>',
        f'<text x="{x0 + 14:.1f}" y="{y0 + 22:.1f}" fill="#f0f6fc" font-size="13" font-weight="600">'
        f'Layer 4: Hardware Co-Sim Subsystem Coverage (AM33-2 + Unicorn ARMv7-A)</text>',
        f'<text x="{x0 + w - 14:.1f}" y="{y0 + 22:.1f}" fill="#3fb950" font-size="11.5" font-weight="600" '
        f'text-anchor="end">Overall {total_cov}/{total_tgt} ({overall:.1f}%)</text>',
    ]
    cols = 2
    col_w = (w - 42.0) / cols
    row_h = 38.0
    for idx, sub in enumerate(subsystems):
        col = idx % cols
        row = idx // cols
        bx = x0 + 14.0 + col * (col_w + 14.0)
        by = y0 + 38.0 + row * row_h
        bar_w = col_w - 190.0
        fill_w = bar_w * (sub["pct"] / 100.0)
        out.append(
            f'<text x="{bx:.1f}" y="{by + 13:.1f}" fill="#c9d1d9" font-size="11.5">'
            f'{html.escape(sub["name"])}</text>'
        )
        bar_x = bx + 148.0
        out.append(
            f'<rect x="{bar_x:.1f}" y="{by + 3:.1f}" width="{bar_w:.1f}" height="12" rx="4" '
            f'fill="#21262d" stroke="#30363d" stroke-width="0.8"/>'
        )
        if fill_w > 0:
            out.append(
                f'<rect x="{bar_x:.1f}" y="{by + 3:.1f}" width="{fill_w:.1f}" height="12" rx="4" '
                f'fill="{sub["color"]}"/>'
            )
        out.append(
            f'<text x="{bar_x + bar_w + 8:.1f}" y="{by + 13:.1f}" fill="#8b949e" font-size="11">'
            f'{sub["covered"]}/{sub["target"]} ({sub["pct"]:.0f}%)</text>'
        )
    return out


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
            "gm1_apply_neural_look_yuyv",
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
            "gm1_clone_look_from_yuyv",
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
    pad_l, pad_r, pad_t, pad_b = 54.0, 260.0, 42.0, 34.0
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

    subsystems = compute_cosim_subsystem_coverage()
    w, h = 1140.0, 992.0
    pw, ph = 1092.0, 214.0
    p4h = 204.0
    gap = 14.0
    x0 = 24.0
    y1 = 72.0
    y2 = y1 + ph + gap
    y3 = y2 + ph + gap
    y4 = y3 + ph + gap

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

    # Layer 4: Per-Subsystem Hardware Co-Sim Coverage Tracker
    parts.extend(
        _render_cosim_subsystem_panel(
            x0=x0,
            y0=y4,
            w=pw,
            h=p4h,
            subsystems=subsystems,
        )
    )

    parts.append("</svg>\n")
    return "\n".join(parts)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Render 3-Layer Verification & Coverage History SVG")
    ap.add_argument("--cov", type=Path, default=DEFAULT_COV_MD, help="VERIFICATION_COVERAGE.md path")
    ap.add_argument("--log", type=Path, default=DEFAULT_LOG, help="COVERAGE_LOG.json path")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Output SVG path")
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
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
