#!/usr/bin/env python3
"""Batch external LUT validator & GM1 SD card packager (`tools/lut_pack.py`).

Scans an input folder for Adobe `.cube` (3D/1D), Panasonic `.vlt`, Autodesk `.3dl`, and
HaldCLUT `.png` files, evaluates every LUT's `ModeA_HybridIsp` Macbeth ΔE accuracy via
`gm1-sim --validate-lut`, normalizes all valid LUTs to GM1-ready `33³` `.cube` files into
`<out_sd>/PRIVATE/LUMIX/LUTS/`, and writes `LUT_REPORT.json`.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
SUPPORTED_EXTS = {".cube", ".vlt", ".3dl", ".png"}


def find_gm1_sim() -> Path:
    for profile in ("release", "debug"):
        cand = ROOT / "target" / profile / "gm1-sim"
        if cand.is_file():
            return cand
    raise FileNotFoundError(
        "gm1-sim binary not found; build it with `cargo build -p gm1-sim --release`"
    )


def validate_and_pack(in_dir: Path, out_sd: Path) -> list[dict]:
    if not in_dir.is_dir():
        raise FileNotFoundError(f"Input LUT directory not found: {in_dir}")
    sim = find_gm1_sim()
    files = sorted(
        p for p in in_dir.iterdir() if p.is_file() and p.suffix.lower() in SUPPORTED_EXTS
    )
    if not files:
        raise ValueError(f"No supported LUT files ({', '.join(sorted(SUPPORTED_EXTS))}) in {in_dir}")

    report: list[dict] = []
    valid_paths: list[Path] = []
    for p in files:
        proc = subprocess.run(
            [str(sim), "--headless", "--validate-lut", str(p)],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            report.append(
                {
                    "source": str(p.name),
                    "status": "error",
                    "error": proc.stderr.strip() or proc.stdout.strip(),
                }
            )
            continue
        line = proc.stdout.strip().splitlines()[-1]
        data = json.loads(line)
        data["source"] = p.name
        data["status"] = "ok"
        report.append(data)
        valid_paths.append(p)

    if valid_paths:
        cmd = [str(sim), "--headless"]
        for vp in valid_paths:
            cmd.extend(["--load-lut", str(vp)])
        cmd.extend(["--export-sd", str(out_sd)])
        subprocess.run(cmd, cwd=ROOT, check=True, stdout=subprocess.DEVNULL)

    report_path = out_sd / "PRIVATE" / "LUMIX" / "LUTS" / "LUT_REPORT.json"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate & pack third-party LUTs for GM-STORM1")
    parser.add_argument("in_dir", type=Path, help="Folder of .cube / .vlt / .3dl / HaldCLUT .png files")
    parser.add_argument("out_sd", type=Path, help="Output SD card root directory")
    args = parser.parse_args()

    report = validate_and_pack(args.in_dir, args.out_sd)
    print(f"{'FILE':<24} {'LUT NAME':<18} {'MEAN ΔE':>8} {'MAX ΔE':>8} {'REC MODE':>10}")
    print("-" * 74)
    for r in report:
        if r["status"] == "ok":
            print(
                f"{r['source']:<24} {r['name']:<18} {r['mean_de']:>8.3f} "
                f"{r['max_de']:>8.3f} {r['recommended_mode']:>10}"
            )
        else:
            print(f"{r['source']:<24} {'ERROR':<18} {'-':>8} {'-':>8} {r['error']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
