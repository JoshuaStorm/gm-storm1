#!/usr/bin/env python3
"""Generate docs/media/perf_history.svg from notes/PERF_LOG.md (zero external deps).

Tracks ARMv7-A per-pixel throughput (insns/px), interactive workflow runtime (ms),
720x480 live-view frame time (ms), and payload code-cave utilization (KiB) over
development commit history.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import html
import math
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LOG = ROOT / "notes" / "PERF_LOG.md"
DEFAULT_OUT = ROOT / "docs" / "media" / "perf_history.svg"

HEADER_RE = re.compile(r"^##\s+(\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2})\s+—\s+`([0-9a-fA-F]+)`")
METRIC_RE = re.compile(r"^- `([^`]+)`:\s*(.+)$")
IPP_RE = re.compile(r"([0-9]+(?:\.[0-9]+)?)\s+insns/px")
MS_RE = re.compile(r"(?:est|720x480:)\s+([0-9]+(?:\.[0-9]+)?)-([0-9]+(?:\.[0-9]+)?)\s+ms")
BYTES_RE = re.compile(r"(\d+)\s+B\b")


@dataclass
class PerfEntry:
    timestamp: str
    sha: str
    order: int
    ipp: dict[str, float] = field(default_factory=dict)
    ms_opt: dict[str, float] = field(default_factory=dict)
    ms_cons: dict[str, float] = field(default_factory=dict)
    payload_kib: float | None = None


def parse_perf_log(path: Path) -> list[PerfEntry]:
    """Parse append-only notes/PERF_LOG.md into chronologically sorted PerfEntry records."""
    entries: list[PerfEntry] = []
    cur: PerfEntry | None = None

    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        m_hdr = HEADER_RE.match(line)
        if m_hdr:
            if cur is not None:
                entries.append(cur)
            cur = PerfEntry(timestamp=m_hdr.group(1), sha=m_hdr.group(2), order=len(entries))
            continue
        if cur is None:
            continue
        m_met = METRIC_RE.match(line)
        if not m_met:
            continue
        name, val = m_met.group(1), m_met.group(2)
        if name == "payload_size_bytes":
            m_b = BYTES_RE.search(val)
            if m_b:
                cur.payload_kib = int(m_b.group(1)) / 1024.0
        m_ipp = IPP_RE.search(val)
        if m_ipp:
            cur.ipp[name] = float(m_ipp.group(1))
        m_ms = MS_RE.search(val)
        if m_ms:
            cur.ms_opt[name] = float(m_ms.group(1))
            cur.ms_cons[name] = float(m_ms.group(2))

    if cur is not None:
        entries.append(cur)

    # Filter out incomplete merge fragments (require payload_kib + at least 3 metrics)
    valid = [
        e for e in entries
        if e.payload_kib is not None and (len(e.ms_opt) >= 3 or len(e.ipp) >= 2)
    ]
    valid.sort(key=lambda e: (e.timestamp, e.order))
    return valid


def _fmt_val(v: float, unit: str) -> str:
    if unit == "KiB":
        return f"{v:.0f} KiB"
    if v >= 100:
        return f"{v:.0f}{unit}"
    if v >= 10:
        return f"{v:.1f}{unit}"
    if v >= 1:
        return f"{v:.2f}{unit}"
    return f"{v:.3f}{unit}"


def _render_panel(
    *,
    x0: float,
    y0: float,
    w: float,
    h: float,
    title: str,
    subtitle: str,
    y_unit: str,
    log_scale: bool,
    n_commits: int,
    series: list[tuple[str, str, list[tuple[int, float]]]],
    y_ticks: list[float],
    ref_lines: list[tuple[float, str, str]] | None = None,
    fill_first: bool = False,
    entries: list[PerfEntry],
) -> list[str]:
    pad_l, pad_r, pad_t, pad_b = 58.0, 20.0, 44.0, 62.0
    px0, py0 = x0 + pad_l, y0 + pad_t
    pw, ph = w - pad_l - pad_r, h - pad_t - pad_b

    y_min, y_max = y_ticks[0], y_ticks[-1]

    def map_x(idx: int) -> float:
        if n_commits <= 1:
            return px0 + pw / 2
        return px0 + (idx / (n_commits - 1)) * pw

    def map_y(val: float) -> float:
        clamped = max(y_min, min(y_max, val))
        if log_scale:
            t = (math.log10(clamped) - math.log10(y_min)) / (
                math.log10(y_max) - math.log10(y_min)
            )
        else:
            t = (clamped - y_min) / (y_max - y_min)
        return py0 + ph - t * ph

    out: list[str] = []
    # Panel card
    out.append(
        f'<rect x="{x0:.1f}" y="{y0:.1f}" width="{w:.1f}" height="{h:.1f}" '
        f'rx="10" fill="#161b22" stroke="#30363d" stroke-width="1"/>'
    )
    out.append(
        f'<text x="{x0 + 16:.1f}" y="{y0 + 23:.1f}" fill="#f0f6fc" '
        f'font-size="13.5" font-weight="600">{html.escape(title)}</text>'
    )
    out.append(
        f'<text x="{x0 + w - 16:.1f}" y="{y0 + 23:.1f}" fill="#8b949e" '
        f'font-size="11" text-anchor="end">{html.escape(subtitle)}</text>'
    )

    # Horizontal grid & Y tick labels
    for tv in y_ticks:
        yy = map_y(tv)
        out.append(
            f'<line x1="{px0:.1f}" y1="{yy:.1f}" x2="{px0 + pw:.1f}" y2="{yy:.1f}" '
            f'stroke="#21262d" stroke-width="1"/>'
        )
        lbl = f"{tv:g}"
        out.append(
            f'<text x="{px0 - 8:.1f}" y="{yy + 3.5:.1f}" fill="#8b949e" '
            f'font-size="10.5" text-anchor="end">{lbl}</text>'
        )

    # Y-axis unit label
    out.append(
        f'<text x="{x0 + 14:.1f}" y="{py0 + ph / 2:.1f}" fill="#6e7681" font-size="10" '
        f'text-anchor="middle" transform="rotate(-90 {x0 + 14:.1f} {py0 + ph / 2:.1f})">'
        f'{html.escape(y_unit)}</text>'
    )

    # X-axis date ticks (start, 25%, 50%, 75%, end)
    if n_commits:
        tick_indices = sorted({0, n_commits // 4, n_commits // 2, (3 * n_commits) // 4, n_commits - 1})
        for ti in tick_indices:
            xx = map_x(ti)
            date_lbl = entries[ti].timestamp[5:10]  # MM-DD
            if entries[0].timestamp[:10] == entries[-1].timestamp[:10]:
                date_lbl = entries[ti].timestamp[11:16]  # HH:MM
            out.append(
                f'<line x1="{xx:.1f}" y1="{py0 + ph:.1f}" x2="{xx:.1f}" y2="{py0 + ph + 4:.1f}" '
                f'stroke="#30363d" stroke-width="1"/>'
            )
            out.append(
                f'<text x="{xx:.1f}" y="{py0 + ph + 16:.1f}" fill="#6e7681" '
                f'font-size="10" text-anchor="middle">{date_lbl}</text>'
            )

    # Reference thresholds (e.g. 60/30 fps frame time or the code-cave limit).
    for rval, rlabel, rcolor in ref_lines or []:
        ry = map_y(rval)
        out.append(
            f'<line x1="{px0:.1f}" y1="{ry:.1f}" x2="{px0 + pw:.1f}" y2="{ry:.1f}" '
            f'stroke="{rcolor}" stroke-width="1.2" stroke-dasharray="5,4" opacity="0.85"/>'
        )
        out.append(
            f'<text x="{px0 + 6:.1f}" y="{ry - 5:.1f}" fill="{rcolor}" '
            f'font-size="10" font-weight="600">{html.escape(rlabel)}</text>'
        )

    # Plot series
    for s_idx, (label, color, pts) in enumerate(series):
        if not pts:
            continue
        coords = [(map_x(i), map_y(v)) for i, v in pts]
        if fill_first and s_idx == 0 and len(coords) >= 2:
            poly = (
                f"{coords[0][0]:.1f},{py0 + ph:.1f} "
                + " ".join(f"{cx:.1f},{cy:.1f}" for cx, cy in coords)
                + f" {coords[-1][0]:.1f},{py0 + ph:.1f}"
            )
            out.append(f'<polygon points="{poly}" fill="{color}" opacity="0.14"/>')
        path_d = "M " + " L ".join(f"{cx:.1f},{cy:.1f}" for cx, cy in coords)
        out.append(
            f'<path d="{path_d}" fill="none" stroke="{color}" '
            f'stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>'
        )
        # Highlight latest point
        lx, ly = coords[-1]
        out.append(
            f'<circle cx="{lx:.1f}" cy="{ly:.1f}" r="3.2" fill="{color}" '
            f'stroke="#0d1117" stroke-width="1.2"/>'
        )

    # Spacious 2-column legend strip at bottom of panel (zero overlap)
    n_cols = 1 if len(series) == 1 else 2
    col_w = (w - 32.0) / n_cols
    for s_idx, (label, color, pts) in enumerate(series):
        col = s_idx % n_cols
        row = s_idx // n_cols
        lx = x0 + 16.0 + col * col_w
        leg_y = y0 + h - (24.0 if len(series) > 2 else 14.0) + row * 14.0
        if pts:
            first_v, last_v = pts[0][1], pts[-1][1]
            suffix = _fmt_val(last_v, f" {y_unit}" if y_unit == "KiB" else f" {y_unit}")
            if y_unit != "KiB" and first_v > last_v * 1.15:
                suffix += f"  ({first_v / last_v:.1f}× faster)"
            text = f"{label}: {suffix}"
        else:
            text = label
        out.append(
            f'<rect x="{lx:.1f}" y="{leg_y - 7.5:.1f}" width="8" height="8" rx="2" fill="{color}"/>'
        )
        out.append(
            f'<text x="{lx + 12:.1f}" y="{leg_y:.1f}" fill="#c9d1d9" font-size="10.2">'
            f'{html.escape(text)}</text>'
        )

    return out


def render_svg(entries: list[PerfEntry]) -> str:
    if not entries:
        raise ValueError("No valid entries parsed from PERF_LOG.md")

    n = len(entries)
    start_date = entries[0].timestamp[:10]
    end_date = entries[-1].timestamp[:10]
    latest_sha = entries[-1].sha
    latest_kib = entries[-1].payload_kib or 0.0
    cave_pct = latest_kib * 100.0 / 440.0

    def extract_ipp(key: str) -> list[tuple[int, float]]:
        return [(i, e.ipp[key]) for i, e in enumerate(entries) if key in e.ipp and e.ipp[key] > 0]

    def extract_ms(key: str) -> list[tuple[int, float]]:
        return [(i, e.ms_opt[key]) for i, e in enumerate(entries) if key in e.ms_opt and e.ms_opt[key] > 0]

    # These full callbacks were added later than the standalone benchmarks.
    # Share the same time window and vertical scale across the two panels.
    callbacks = [
        ("live_hud_720x480", "Live HUD"),
        ("live_peaking_720x480", "Live HUD + focus peaking"),
    ]
    live = [e for e in entries if any(key in e.ms_opt for key, _ in callbacks)]
    pw, ph = 538.0, 302.0
    gap = 16.0
    w, h = 1140.0, 712.0
    if live:
        h += ph + gap
    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {int(w)} {int(h)}" '
        f'width="{int(w)}" height="{int(h)}" '
        f'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
        f'<rect width="{int(w)}" height="{int(h)}" rx="12" fill="#0d1117"/>',
        # Header
        '<text x="24" y="34" fill="#f0f6fc" font-size="18" font-weight="700">'
        'GM-STORM1 ARMv7-A Performance History</text>',
        f'<text x="24" y="54" fill="#8b949e" font-size="11.5">'
        f'Auto-generated from notes/PERF_LOG.md · {n} logged commits ({start_date} → {end_date}) · '
        f'Unicorn ARMv7-A instruction counts and modeled latency</text>',
        f'<text x="{w - 24:.0f}" y="36" fill="#58a6ff" font-size="12" font-weight="600" '
        f'text-anchor="end">Latest `{html.escape(latest_sha)}` · {latest_kib:.1f} / 440 KiB ({cave_pct:.1f}%)</text>',
    ]

    top_y = 72.0
    bot_y = top_y + ph + gap
    left_x = 24.0
    right_x = left_x + pw + gap

    # Panel 1: Per-pixel throughput (insns/px, log scale)
    parts.extend(
        _render_panel(
            x0=left_x,
            y0=top_y,
            w=pw,
            h=ph,
            title="Per-Pixel Throughput (insns/px)",
            subtitle="Lower is faster · log scale",
            y_unit="insns/px",
            log_scale=True,
            n_commits=n,
            y_ticks=[2, 5, 10, 25, 50, 100, 250, 600],
            series=[
                ("Mode B 33³ (capture)", "#58a6ff", extract_ipp("workflow_mode_b_yuyv_720x480_est")),
                ("Halation", "#ff7b72", extract_ipp("fx_halation_cine800t")),
                ("Halide Grain", "#3fb950", extract_ipp("grain_organic_halide_large")),
                ("Dye Grain", "#d2a8ff", extract_ipp("grain_color_dye_cloud_large")),
            ],
            entries=entries,
        )
    )

    # Panel 2: Interactive UI & LUT solver latency (ms, log scale)
    parts.extend(
        _render_panel(
            x0=right_x,
            y0=top_y,
            w=pw,
            h=ph,
            title="Interactive UI & LUT Solver Runtime (ms)",
            subtitle="320 MIPS est · log scale",
            y_unit="ms",
            log_scale=True,
            n_commits=n,
            y_ticks=[0.02, 0.1, 0.5, 2, 10, 50, 300],
            ref_lines=[
                (16.67, "16.67 ms (60 fps)", "#3fb950"),
                (1000 / 30, "33.33 ms (30 fps)", "#d29922"),
            ],
            series=[
                ("33³ Rebake", "#f0883e", extract_ms("workflow_slider_rebake_33_and_solve")),
                ("HUD draw only", "#58a6ff", extract_ms("workflow_hud_render_720x480")),
                ("10³ Preview", "#a5d6ff", extract_ms("workflow_slider_preview_10_fast")),
                ("ISP Upload", "#3fb950", extract_ms("workflow_isp_lut_upload_10x10x10")),
            ],
            entries=entries,
        )
    )

    # Panel 3: 720x480 Live-View Pipeline Runtime (ms, log scale)
    parts.extend(
        _render_panel(
            x0=left_x,
            y0=bot_y,
            w=pw,
            h=ph,
            title="720×480 Runtime (ms)",
            subtitle="320 MIPS est · log scale",
            y_unit="ms",
            log_scale=True,
            n_commits=n,
            y_ticks=[2, 5, 16.7, 50, 150, 600],
            ref_lines=[
                (16.67, "16.67 ms (60 fps)", "#3fb950"),
                (1000 / 30, "33.33 ms (30 fps)", "#d29922"),
            ],
            series=[
                ("Halation", "#ff7b72", extract_ms("fx_halation_cine800t")),
                ("Mode B 33³ (capture)", "#58a6ff", extract_ms("workflow_mode_b_yuyv_720x480_est")),
                ("Glitch Rack", "#f0883e", extract_ms("fx_glitch_bent_cmos")),
                ("Halide Grain", "#3fb950", extract_ms("grain_organic_halide_large")),
            ],
            entries=entries,
        )
    )

    # Panel 4: ARMv7-A Payload Size vs 440 KiB Code Cave
    payload_pts = [(i, e.payload_kib) for i, e in enumerate(entries) if e.payload_kib is not None]
    parts.extend(
        _render_panel(
            x0=right_x,
            y0=bot_y,
            w=pw,
            h=ph,
            title="ARMv7-A Firmware Payload vs. Code Cave",
            subtitle="440 KiB static limit · linear",
            y_unit="KiB",
            log_scale=False,
            n_commits=n,
            y_ticks=[0, 100, 200, 300, 400, 460],
            ref_lines=[(440.0, "440 KiB Code-Cave Limit", "#f85149")],
            fill_first=True,
            series=[
                ("gm1-payload.bin", "#a371f7", payload_pts),
            ],
            entries=entries,
        )
    )

    if live:
        peak_ms = max(e.ms_cons.get(key, 0) for e in live for key, _ in callbacks)
        step = max(5, math.ceil(peak_ms / 5))
        for x, (key, label) in zip((left_x, right_x), callbacks):
            fast = [(i, e.ms_opt[key]) for i, e in enumerate(live) if key in e.ms_opt]
            slow = [(i, e.ms_cons[key]) for i, e in enumerate(live) if key in e.ms_cons]
            parts.extend(
                _render_panel(
                    x0=x,
                    y0=bot_y + ph + gap,
                    w=pw,
                    h=ph,
                    title=f"{label} · 720×480",
                    subtitle="Full callback · estimated ms",
                    y_unit="ms",
                    log_scale=False,
                    n_commits=len(live),
                    y_ticks=[max(40, step * 5) * i / 5 for i in range(6)],
                    ref_lines=[
                        (1000 / 60, "16.67 ms (60 fps)", "#3fb950"),
                        (1000 / 30, "33.33 ms (30 fps)", "#d29922"),
                    ],
                    series=[("320 MIPS", "#58a6ff", fast), ("150 MIPS", "#f0883e", slow)],
                    entries=live,
                )
            )

    parts.append("</svg>\n")
    return "\n".join(parts)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Render ARMv7-A performance history SVG from PERF_LOG.md")
    ap.add_argument("--log", type=Path, default=DEFAULT_LOG, help="Input PERF_LOG.md path")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Output SVG path")
    args = ap.parse_args(argv)

    entries = parse_perf_log(args.log)
    svg = render_svg(entries)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(svg, encoding="utf-8")
    print(f"[plot_perf_log] Wrote {args.out} ({len(entries)} commits, {len(svg):,} B)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
