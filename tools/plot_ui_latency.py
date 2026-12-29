#!/usr/bin/env python3
"""Generate docs/media/ui_latency.svg from notes/PERF_LOG.md (zero external deps).

Visualizes every Stage 6 physical-silicon UI interaction latency (optimistic 320 MIPS to
conservative 150 MIPS + L1/UniPhier L2 cache-line cost) against the 100 ms responsiveness
target and the 16.67 ms (60 fps) reference line.
"""
from __future__ import annotations

import argparse
import html
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import plot_perf_log  # type: ignore  # noqa: E402

DEFAULT_LOG = ROOT / "notes" / "PERF_LOG.md"
DEFAULT_OUT = ROOT / "docs" / "media" / "ui_latency.svg"
BUDGET_MS = 100.0
FPS60_MS = 1000.0 / 60.0

UI_LABELS: list[tuple[str, str]] = [
    ("ui_stage6_open_qmenu", "Open Quick Menu (Q.MENU)"),
    ("ui_stage6_quick_scroll_cached", "Quick Menu scroll (cached LUT)"),
    ("ui_stage6_quick_scroll_uncached", "Quick Menu scroll (uncached, debounced)"),
    ("ui_stage6_quick_scroll_page_wrap", "Quick Menu scroll (page 2 wrap)"),
    ("ui_stage6_rapid_dial_burst_4x", "Rapid 4x rear-dial burst"),
    ("ui_stage6_slot_cycle_lr", "Cycle custom slot (L/R)"),
    ("ui_stage6_open_lut_editor", "Open LUT Editor (MENU/SET)"),
    ("ui_stage6_edit_base_lut", "Editor: edit Base LUT (Dial)"),
    ("ui_stage6_editor_row_nav", "Editor: row nav (Up/Down)"),
    ("ui_stage6_edit_opacity", "Editor: edit Opacity slider"),
    ("ui_stage6_edit_contrast", "Editor: edit Contrast slider"),
    ("ui_stage6_apply_save_slot", "Editor: Apply / Save Custom Slot"),
    ("ui_stage6_tab_grade_to_fx", "Editor: switch Grade -> FX tab"),
    ("ui_stage6_edit_grain_algo", "Editor FX: edit Grain Algorithm"),
    ("ui_stage6_edit_halation", "Editor FX: edit Halation mode"),
    ("ui_stage6_edit_light_leak", "Editor FX: edit Light Leak mode"),
    ("ui_stage6_edit_date_stamp", "Editor FX: edit Date Stamp"),
    ("ui_stage6_open_glitch_rack", "Open Glitch Rack (MENU/SET)"),
    ("ui_stage6_edit_glitch_layer", "Glitch Rack: edit layer"),
    ("ui_stage6_glitch_back_to_quick", "Glitch Rack -> Quick Menu"),
    ("ui_stage6_edit_ui_palette", "Editor FX: edit UI Palette"),
    ("ui_stage6_editor_back_to_quick", "Editor -> Quick Menu (Q.MENU)"),
    ("ui_stage6_close_qmenu_toggle", "Close shell (Q.MENU toggle)"),
    ("ui_stage6_close_apply_pending", "Close + Apply pending ISP bake (DISP)"),
    ("ui_stage6_close_disp", "Close shell clean (DISP)"),
    ("ui_stage6_debounced_isp_bake", "Background 9x9x9 ISP bake (150ms idle)"),
    ("ui_stage6_idle_poll", "Idle poll while menu open"),
    ("live_hud_720x480", "Live View HUD frame (720x480)"),
    ("live_peaking_720x480", "Live View + Focus Peaking (720x480)"),
    ("workflow_1btn_iso_dial_tick", "1-Button ISO dial tick"),
]


def render_ui_latency_svg(entries: list[plot_perf_log.PerfEntry]) -> str:
    latest = None
    for e in reversed(entries):
        if any(k.startswith("ui_stage6_") for k in e.ms_cons):
            latest = e
            break
    if latest is None:
        raise ValueError("No ui_stage6_* metrics found in notes/PERF_LOG.md")

    rows: list[tuple[str, float, float]] = []
    for key, label in UI_LABELS:
        if key in latest.ms_cons and key in latest.ms_opt:
            rows.append((label, latest.ms_opt[key], latest.ms_cons[key]))

    width = 960
    pad_l, pad_r, pad_t, pad_b = 278, 128, 76, 48
    row_h = 26
    chart_w = width - pad_l - pad_r
    chart_h = len(rows) * row_h
    height = pad_t + chart_h + pad_b

    max_ms = max(BUDGET_MS * 1.12, max((c for _, _, c in rows), default=BUDGET_MS) * 1.12)

    def x_pos(ms: float) -> float:
        return pad_l + (ms / max_ms) * chart_w

    out: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">',
        '<defs><style>',
        '  text { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }',
        '  .title { fill: #f0f6fc; font-size: 18px; font-weight: 700; }',
        '  .sub { fill: #8b949e; font-size: 12px; }',
        '  .lbl { fill: #c9d1d9; font-size: 11.5px; }',
        '  .val { fill: #e6edf3; font-size: 11px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }',
        '  .tick { fill: #8b949e; font-size: 10.5px; }',
        '</style></defs>',
        f'<rect width="{width}" height="{height}" rx="10" fill="#0d1117" stroke="#30363d" stroke-width="1"/>',
        f'<text x="24" y="34" class="title">GM-STORM1 UI Interaction Latency (ARMv7-A 722x480 32-bit OSD)</text>',
        f'<text x="24" y="54" class="sub">Commit {html.escape(latest.sha)} ({html.escape(latest.timestamp)}) — bar: 320 MIPS opt to 150 MIPS cons + L1/UniPhier L2 flush | target &lt; 100 ms</text>',
    ]

    # Grid ticks
    for tick_ms in (0, 20, 40, 60, 80, 100):
        tx = x_pos(tick_ms)
        stroke = "#f85149" if tick_ms == 100 else "#21262d"
        dash = ' stroke-dasharray="5,4"' if tick_ms == 100 else ""
        sw = "1.6" if tick_ms == 100 else "1"
        out.append(
            f'<line x1="{tx:.1f}" y1="{pad_t - 6}" x2="{tx:.1f}" y2="{pad_t + chart_h}" '
            f'stroke="{stroke}" stroke-width="{sw}"{dash}/>'
        )
        cls = "tick"
        fill = ' fill="#f85149" font-weight="600"' if tick_ms == 100 else ""
        lbl = "100 ms budget" if tick_ms == 100 else f"{tick_ms} ms"
        out.append(
            f'<text x="{tx:.1f}" y="{pad_t + chart_h + 18}" text-anchor="middle" class="{cls}"{fill}>{lbl}</text>'
        )

    # 60 fps reference line (16.67 ms)
    x60 = x_pos(FPS60_MS)
    out.append(
        f'<line x1="{x60:.1f}" y1="{pad_t - 6}" x2="{x60:.1f}" y2="{pad_t + chart_h}" '
        f'stroke="#3fb950" stroke-width="1.2" stroke-dasharray="3,3"/>'
    )
    out.append(
        f'<text x="{x60:.1f}" y="{pad_t - 10}" text-anchor="middle" fill="#3fb950" font-size="10">60 fps (16.7 ms)</text>'
    )

    for idx, (label, ms_opt, ms_cons) in enumerate(rows):
        y0 = pad_t + idx * row_h
        cy = y0 + row_h / 2
        if idx % 2 == 0:
            out.append(
                f'<rect x="16" y="{y0}" width="{width - 32}" height="{row_h}" fill="#161b22" opacity="0.55"/>'
            )
        out.append(
            f'<text x="{pad_l - 10}" y="{cy + 4:.1f}" text-anchor="end" class="lbl">{html.escape(label)}</text>'
        )
        x0 = x_pos(0.0)
        x_opt = x_pos(ms_opt)
        x_cons = x_pos(ms_cons)
        color = "#3fb950" if ms_cons <= FPS60_MS else ("#58a6ff" if ms_cons < BUDGET_MS else "#f85149")
        # Optimistic solid bar + conservative range bar
        out.append(
            f'<rect x="{x0:.1f}" y="{cy - 6:.1f}" width="{max(2.0, x_opt - x0):.1f}" height="12" rx="2" fill="{color}"/>'
        )
        if x_cons > x_opt:
            out.append(
                f'<rect x="{x_opt:.1f}" y="{cy - 6:.1f}" width="{max(1.5, x_cons - x_opt):.1f}" height="12" rx="2" fill="{color}" opacity="0.45"/>'
            )
        val_txt = f"{ms_opt:.1f}-{ms_cons:.1f} ms" if ms_cons >= 0.1 else f"{ms_cons:.2f} ms"
        out.append(
            f'<text x="{x_cons + 8:.1f}" y="{cy + 4:.1f}" class="val">{val_txt}</text>'
        )

    out.append("</svg>\n")
    return "\n".join(out)


def main() -> int:
    parser = argparse.ArgumentParser(description="Render docs/media/ui_latency.svg from notes/PERF_LOG.md")
    parser.add_argument("--log", type=Path, default=DEFAULT_LOG)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = parser.parse_args()
    entries = plot_perf_log.parse_perf_log(args.log)
    svg = render_ui_latency_svg(entries)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(svg, encoding="utf-8")
    print(f"Wrote {args.out} ({len(svg)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
