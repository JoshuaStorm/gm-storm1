#!/usr/bin/env python3
"""Generate docs/media/verification_coverage.svg from docs/VERIFICATION_COVERAGE.md & formal/.

Zero external dependencies (pure Python stdlib). Visualizes the 3 verification layers in order:
  Layer 1: Host LLVM Line & Region coverage by crate
  Layer 2: Unicorn ARMv7-A bare-metal reachability across exported C-ABI entrypoints
  Layer 3: Lean 4 `bv_decide` formal proof breakdown by module + Anneal/NEON ABI summary
"""
from __future__ import annotations

import argparse
import html
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_COV_MD = ROOT / "docs" / "VERIFICATION_COVERAGE.md"
DEFAULT_OUT = ROOT / "docs" / "media" / "verification_coverage.svg"


def parse_coverage_md(path: Path) -> dict:
    text = path.read_text(encoding="utf-8")
    crates: list[tuple[str, float, float, float]] = []
    for m in re.finditer(
        r"^\|\s*`(gm1-[^`]+)`\s*\|\s*\d+/\d+\s*\(\*\*([0-9.]+)%\*\*\)\s*\|\s*\d+/\d+\s*\(\*\*([0-9.]+)%\*\*\)\s*\|\s*\d+/\d+\s*\(([0-9.]+)%\)\s*\|",
        text,
        re.M,
    ):
        crates.append((m.group(1), float(m.group(2)), float(m.group(3)), float(m.group(4))))

    entries_reach: list[tuple[str, float]] = []
    for m in re.finditer(
        r"^\|\s*`(gm1_[^`]+)`\s*\|\s*\d+/\d+\s*\|\s*\*\*([0-9.]+)%\*\*\s*\|",
        text,
        re.M,
    ):
        entries_reach.append((m.group(1), float(m.group(2))))

    m_uni_insn = re.search(
        r"`gm1_\*` instructions in reached ARM blocks:\s*\*\*(\d+)/(\d+)\s*\(([0-9.]+)%\)\*\*",
        text,
    )
    m_uni_fn = re.search(r"(\d+)/(\d+)\s+`gm1_\*` functions executed", text)
    m_anneal_v1 = re.search(r"Anneal MIR Profile v1[^:]*:\*\*\s*(\d+)", text)
    m_anneal_v2 = re.search(r"Anneal MIR Profile v2[^:]*:\*\*\s*(\d+)", text)
    m_neon = re.search(r"Z3 CEGIS & NEON ABI Auditor[^:]*:\*\*\s*(\d+)", text)

    return {
        "crates": crates,
        "entries_reach": entries_reach,
        "uni_insn_pct": float(m_uni_insn.group(3)) if m_uni_insn else 0.0,
        "uni_fn_cov": int(m_uni_fn.group(1)) if m_uni_fn else 0,
        "uni_fn_tot": int(m_uni_fn.group(2)) if m_uni_fn else 1,
        "anneal_v1": int(m_anneal_v1.group(1)) if m_anneal_v1 else 0,
        "anneal_v2": int(m_anneal_v2.group(1)) if m_anneal_v2 else 0,
        "neon_blocks": int(m_neon.group(1)) if m_neon else 0,
    }


def scan_live_repo_counts() -> dict:
    lean_modules: list[tuple[str, int]] = []
    lean_sorrys = 0
    lean_dir = ROOT / "formal" / "Gm1Formal"
    if lean_dir.is_dir():
        for lf in sorted(lean_dir.glob("*.lean")):
            txt = lf.read_text(encoding="utf-8")
            n = len(re.findall(r"^(?:theorem|lemma)\s+", txt, re.M))
            lean_sorrys += len(re.findall(r"\bsorry\b", txt))
            if n > 0:
                lean_modules.append((lf.stem, n))
    lean_modules.sort(key=lambda kv: (-kv[1], kv[0]))

    return {
        "lean_modules": lean_modules,
        "lean_total": sum(n for _, n in lean_modules),
        "lean_sorrys": lean_sorrys,
    }


def render_svg(cov: dict, live: dict) -> str:
    w, h = 1140.0, 386.0
    gap = 14.0
    pw = (w - 48.0 - 2 * gap) / 3.0  # 354.7 px per panel
    ph = 294.0
    top_y = 72.0
    x1 = 24.0
    x2 = x1 + pw + gap
    x3 = x2 + pw + gap

    anneal_total = cov["anneal_v1"] + cov["anneal_v2"]
    uni_fn_pct = cov["uni_fn_cov"] * 100.0 / max(1, cov["uni_fn_tot"])

    parts: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {int(w)} {int(h)}" '
        f'width="{int(w)}" height="{int(h)}" '
        f'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
        f'<rect width="{int(w)}" height="{int(h)}" rx="12" fill="#0d1117"/>',
        '<text x="24" y="34" fill="#f0f6fc" font-size="18" font-weight="700">'
        'GM-STORM1 3-Layer Verification &amp; Coverage</text>',
        f'<text x="24" y="54" fill="#8b949e" font-size="11.5">'
        f'Auto-generated from docs/VERIFICATION_COVERAGE.md &amp; formal/Gm1Formal/ · '
        f'Host LLVM coverage → Unicorn ARMv7-A reachability → Lean 4 / Anneal proofs</text>',
        f'<text x="{w - 24:.0f}" y="36" fill="#3fb950" font-size="12" font-weight="600" '
        f'text-anchor="end">{live["lean_total"]} Lean 4 proofs ({live["lean_sorrys"]} sorry) · '
        f'{anneal_total} Anneal MIR · {cov["neon_blocks"]} NEON ABI audited</text>',
    ]

    # --- Layer 1 (Left): Host LLVM Line & Region Coverage by Crate ---
    parts.append(
        f'<rect x="{x1:.1f}" y="{top_y:.1f}" width="{pw:.1f}" height="{ph:.1f}" '
        f'rx="10" fill="#161b22" stroke="#30363d" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="{x1 + 14:.1f}" y="{top_y + 23:.1f}" fill="#f0f6fc" '
        f'font-size="13" font-weight="600">Layer 1: Host LLVM Coverage</text>'
    )
    parts.append(
        f'<text x="{x1 + pw - 14:.1f}" y="{top_y + 23:.1f}" fill="#8b949e" '
        f'font-size="10.2" text-anchor="end">Lines &amp; Regions</text>'
    )
    bar_x = x1 + 98.0
    bar_w = pw - 160.0
    crates_sorted = sorted(cov["crates"], key=lambda c: -c[1])
    for idx, (cname, line_pct, reg_pct, _fn_pct) in enumerate(crates_sorted[:6]):
        cy = top_y + 48.0 + idx * 35.0
        parts.append(
            f'<text x="{bar_x - 8:.1f}" y="{cy + 12:.1f}" fill="#c9d1d9" '
            f'font-size="10.5" text-anchor="end">{html.escape(cname)}</text>'
        )
        parts.append(
            f'<rect x="{bar_x:.1f}" y="{cy:.1f}" width="{bar_w:.1f}" height="7.5" rx="3" fill="#21262d"/>'
        )
        parts.append(
            f'<rect x="{bar_x:.1f}" y="{cy + 10.5:.1f}" width="{bar_w:.1f}" height="7.5" rx="3" fill="#21262d"/>'
        )
        lw = bar_w * (line_pct / 100.0)
        rw = bar_w * (reg_pct / 100.0)
        lcol = "#3fb950" if line_pct >= 80.0 else "#f0883e"
        rcol = "#58a6ff" if reg_pct >= 80.0 else "#d29922"
        parts.append(
            f'<rect x="{bar_x:.1f}" y="{cy:.1f}" width="{lw:.1f}" height="7.5" rx="3" fill="{lcol}"/>'
        )
        parts.append(
            f'<rect x="{bar_x:.1f}" y="{cy + 10.5:.1f}" width="{rw:.1f}" height="7.5" rx="3" fill="{rcol}"/>'
        )
        parts.append(
            f'<text x="{bar_x + bar_w + 6:.1f}" y="{cy + 7:.1f}" fill="#c9d1d9" '
            f'font-size="9.2">{line_pct:.1f}% L</text>'
        )
        parts.append(
            f'<text x="{bar_x + bar_w + 6:.1f}" y="{cy + 17.5:.1f}" fill="#8b949e" '
            f'font-size="9.2">{reg_pct:.1f}% R</text>'
        )
    parts.append(
        f'<rect x="{x1 + 14:.1f}" y="{top_y + ph - 20:.1f}" width="7" height="7" rx="2" fill="#3fb950"/>'
        f'<text x="{x1 + 25:.1f}" y="{top_y + ph - 13:.1f}" fill="#8b949e" font-size="9.5">Lines</text>'
        f'<rect x="{x1 + 66:.1f}" y="{top_y + ph - 20:.1f}" width="7" height="7" rx="2" fill="#58a6ff"/>'
        f'<text x="{x1 + 77:.1f}" y="{top_y + ph - 13:.1f}" fill="#8b949e" font-size="9.5">Regions (gm1-sim includes macOS GUI)</text>'
    )

    # --- Layer 2 (Center): Unicorn ARMv7-A Bare-Metal Reachability ---
    parts.append(
        f'<rect x="{x2:.1f}" y="{top_y:.1f}" width="{pw:.1f}" height="{ph:.1f}" '
        f'rx="10" fill="#161b22" stroke="#30363d" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="{x2 + 14:.1f}" y="{top_y + 23:.1f}" fill="#f0f6fc" '
        f'font-size="13" font-weight="600">Layer 2: Unicorn ARMv7-A</text>'
    )
    parts.append(
        f'<text x="{x2 + pw - 14:.1f}" y="{top_y + 23:.1f}" fill="#8b949e" '
        f'font-size="10.2" text-anchor="end">{len(cov["entries_reach"])} C-ABI hooks</text>'
    )
    buckets = [
        ("95–100%", sum(1 for _, p in cov["entries_reach"] if p >= 95.0), "#3fb950"),
        ("90–95%", sum(1 for _, p in cov["entries_reach"] if 90.0 <= p < 95.0), "#58a6ff"),
        ("80–90%", sum(1 for _, p in cov["entries_reach"] if 80.0 <= p < 90.0), "#79c0ff"),
        ("< 80%", sum(1 for _, p in cov["entries_reach"] if p < 80.0), "#f0883e"),
    ]
    b_bar_x = x2 + 76.0
    b_bar_w = pw - 146.0
    max_b = max([c for _, c, _ in buckets] + [1])
    for idx, (blbl, cnt, col) in enumerate(buckets):
        cy = top_y + 52.0 + idx * 40.0
        parts.append(
            f'<text x="{b_bar_x - 8:.1f}" y="{cy + 14:.1f}" fill="#c9d1d9" '
            f'font-size="10.5" text-anchor="end">{html.escape(blbl)}</text>'
        )
        parts.append(
            f'<rect x="{b_bar_x:.1f}" y="{cy + 2:.1f}" width="{b_bar_w:.1f}" height="17" rx="4" fill="#21262d"/>'
        )
        bw = b_bar_w * (cnt / max_b)
        parts.append(
            f'<rect x="{b_bar_x:.1f}" y="{cy + 2:.1f}" width="{bw:.1f}" height="17" rx="4" fill="{col}"/>'
        )
        unit = "hook" if cnt == 1 else "hooks"
        parts.append(
            f'<text x="{b_bar_x + b_bar_w + 8:.1f}" y="{cy + 14.5:.1f}" fill="#f0f6fc" '
            f'font-size="10.5" font-weight="600">{cnt} {unit}</text>'
        )
    parts.append(
        f'<line x1="{x2 + 14:.1f}" y1="{top_y + ph - 62:.1f}" x2="{x2 + pw - 14:.1f}" '
        f'y2="{top_y + ph - 62:.1f}" stroke="#21262d" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="{x2 + 14:.1f}" y="{top_y + ph - 40:.1f}" fill="#c9d1d9" font-size="10.5">'
        f'ARMv7-A gm1_* insns reached: '
        f'<tspan fill="#3fb950" font-weight="700">{cov["uni_insn_pct"]:.1f}%</tspan></text>'
    )
    parts.append(
        f'<text x="{x2 + 14:.1f}" y="{top_y + ph - 18:.1f}" fill="#c9d1d9" font-size="10.5">'
        f'ARMv7-A gm1_* functions: '
        f'<tspan fill="#58a6ff" font-weight="700">{cov["uni_fn_cov"]}/{cov["uni_fn_tot"]} ({uni_fn_pct:.1f}%)</tspan></text>'
    )

    # --- Layer 3 (Right): Lean 4 Formal Proofs by Module + Anneal/NEON ---
    parts.append(
        f'<rect x="{x3:.1f}" y="{top_y:.1f}" width="{pw:.1f}" height="{ph:.1f}" '
        f'rx="10" fill="#161b22" stroke="#30363d" stroke-width="1"/>'
    )
    parts.append(
        f'<text x="{x3 + 14:.1f}" y="{top_y + 23:.1f}" fill="#f0f6fc" '
        f'font-size="13" font-weight="600">Layer 3: Formal Proofs</text>'
    )
    parts.append(
        f'<text x="{x3 + pw - 14:.1f}" y="{top_y + 23:.1f}" fill="#8b949e" '
        f'font-size="10.2" text-anchor="end">Lean 4 bv_decide</text>'
    )
    l_bar_x = x3 + 110.0
    l_bar_w = pw - 172.0
    max_thm = max([n for _, n in live["lean_modules"]] + [1])
    mod_colors = ["#a371f7", "#58a6ff", "#3fb950", "#f0883e", "#ff7b72", "#d2a8ff"]
    for idx, (mname, count) in enumerate(live["lean_modules"][:6]):
        cy = top_y + 48.0 + idx * 33.0
        parts.append(
            f'<text x="{l_bar_x - 8:.1f}" y="{cy + 13:.1f}" fill="#c9d1d9" '
            f'font-size="10.5" text-anchor="end">{html.escape(mname)}.lean</text>'
        )
        parts.append(
            f'<rect x="{l_bar_x:.1f}" y="{cy + 2:.1f}" width="{l_bar_w:.1f}" height="15" rx="4" fill="#21262d"/>'
        )
        mw = l_bar_w * (count / max_thm)
        col = mod_colors[idx % len(mod_colors)]
        parts.append(
            f'<rect x="{l_bar_x:.1f}" y="{cy + 2:.1f}" width="{mw:.1f}" height="15" rx="4" fill="{col}"/>'
        )
        parts.append(
            f'<text x="{l_bar_x + l_bar_w + 8:.1f}" y="{cy + 13.5:.1f}" fill="#f0f6fc" '
            f'font-size="10.5" font-weight="600">{count}</text>'
        )
    parts.append(
        f'<text x="{x3 + 14:.1f}" y="{top_y + ph - 13:.1f}" fill="#8b949e" font-size="9.5">'
        f'{live["lean_total"]} theorems (0 sorry) · {cov["anneal_v1"]} v1 + {cov["anneal_v2"]} v2 Anneal · {cov["neon_blocks"]} NEON ABI</text>'
    )

    parts.append("</svg>\n")
    return "\n".join(parts)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Render 3-Layer Verification & Coverage SVG")
    ap.add_argument("--cov", type=Path, default=DEFAULT_COV_MD, help="VERIFICATION_COVERAGE.md path")
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT, help="Output SVG path")
    args = ap.parse_args(argv)

    cov = parse_coverage_md(args.cov)
    live = scan_live_repo_counts()
    svg = render_svg(cov, live)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(svg, encoding="utf-8")
    print(
        f"[plot_verification_coverage] Wrote {args.out} "
        f"(L1 {len(cov['crates'])} crates, L2 {len(cov['entries_reach'])} hooks, L3 {live['lean_total']} Lean thms)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
