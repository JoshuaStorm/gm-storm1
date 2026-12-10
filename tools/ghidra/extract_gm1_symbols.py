#!/usr/bin/env python3
"""Automated macOS Ghidra Headless symbol extractor for DMC-GM1 (GM1__V11.bin).

Runs Ghidra analyzeHeadless on the decoded ARMv7-A `03_armcode.decoded.bin`
component, scans free code caves in both `03_armcode.decoded.bin` and
`00_program.decoded.bin`, extracts upstream MN103 LUT/opacity-cache metadata
from `vendor/lumix-firmware-research/recipes/gm1-v11-luts.json`, and writes
`build/gm1_v11_symbols.json`.
"""
from __future__ import annotations

import argparse
import glob
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DECODED_DIR = ROOT / "build" / "gm1-v11-decoded"
DEFAULT_RECIPE = ROOT / "vendor" / "lumix-firmware-research" / "recipes" / "gm1-v11-luts.json"
DEFAULT_OUT = ROOT / "build" / "gm1_v11_symbols.json"


def find_analyze_headless() -> Path | None:
    env_path = os.environ.get("GHIDRA_HEADLESS")
    if env_path and Path(env_path).is_file():
        return Path(env_path)
    which_path = shutil.which("analyzeHeadless")
    if which_path:
        return Path(which_path)
    candidates = sorted(
        glob.glob("/opt/homebrew/Cellar/ghidra/*/libexec/support/analyzeHeadless")
        + glob.glob("/usr/local/Cellar/ghidra/*/libexec/support/analyzeHeadless")
        + glob.glob("/Applications/ghidra*/support/analyzeHeadless"),
        reverse=True,
    )
    return Path(candidates[0]) if candidates else None


def find_code_caves(bin_path: Path, base_addr: int, min_bytes: int = 16384) -> list[dict]:
    data = bin_path.read_bytes()
    caves: list[dict] = []
    n = len(data)
    for fill in (0x00, 0xFF):
        i = 0
        while i < n:
            if data[i] == fill:
                j = i
                while j < n and data[j] == fill:
                    j += 1
                size = j - i
                if size >= min_bytes:
                    aligned_start = (base_addr + i + 0xFFF) & ~0xFFF
                    aligned_end = (base_addr + j) & ~0xFFF
                    caves.append({
                        "start": f"0x{base_addr + i:08x}",
                        "end": f"0x{base_addr + j:08x}",
                        "aligned_start": f"0x{aligned_start:08x}",
                        "aligned_end": f"0x{aligned_end:08x}",
                        "bytes": size,
                        "aligned_bytes": max(0, aligned_end - aligned_start),
                        "fill": f"0x{fill:02x}",
                    })
                i = j
            else:
                i += 1
    caves.sort(key=lambda c: c["bytes"], reverse=True)
    return caves


def load_mn103_research_symbols(research_dir: Path) -> dict[str, str]:
    syms: dict[str, str] = {}
    if not research_dir.is_dir():
        return syms
    for asm_path in sorted(research_dir.glob("gm1_lut_*.S")):
        text = asm_path.read_text(errors="replace")
        for m in re.finditer(r"^\s*\.equ\s+([A-Za-z0-9_]+)\s*,\s*(0x[0-9a-fA-F]+)", text, re.M):
            syms[m.group(1)] = m.group(2)
    return dict(sorted(syms.items()))


def load_upstream_recipe(recipe_path: Path) -> dict:
    if not recipe_path.is_file():
        return {}
    raw = json.loads(recipe_path.read_text())
    components = {}
    for comp in raw.get("components", []):
        edits = comp.get("edits", [])
        components[comp["name"]] = {
            "bytes": comp.get("bytes"),
            "write_bytes": comp.get("write_bytes"),
            "source_sha256": comp.get("source_sha256"),
            "target_sha256": comp.get("target_sha256"),
            "edit_count": len(edits),
        }
    return {
        "recipe_id": raw.get("id"),
        "description": raw.get("description"),
        "components": components,
        "known_mn103_symbols": {
            "opacity_cache_hook": "0x407f434a",
            "opacity_cache_routine": "0x40740000",
            "opacity_blend_table_bytes": 2188,
            "native_lut_grid": "9x9x9_6bit",
            "saved_lut_cells": 10,
            "pool10_arena_start": "0x13000000",
            "pool10_arena_end": "0x13200000",
            "movie_pool1_start": "0x13200000",
            "movie_pool1_end": "0x18600000",
            "nor_programming_prefix_limit": "0x00880000",
            "unsigned_policy_flag_ram": "0x70903814",
        },
    }


def find_java_home() -> str | None:
    if os.environ.get("JAVA_HOME"):
        return os.environ["JAVA_HOME"]
    candidates = sorted(
        glob.glob("/opt/homebrew/opt/openjdk*/libexec/openjdk.jdk/Contents/Home")
        + glob.glob("/opt/homebrew/opt/openjdk*")
        + glob.glob("/usr/local/opt/openjdk*/libexec/openjdk.jdk/Contents/Home"),
        reverse=True,
    )
    for c in candidates:
        if Path(c, "bin", "java").is_file():
            return c
    return None


def run_ghidra_armcode(
    headless: Path,
    armcode_bin: Path,
    project_dir: Path,
    raw_json: Path,
    decomp_c: Path,
    reuse_project: bool = False,
) -> dict:
    project_dir.mkdir(parents=True, exist_ok=True)
    script_dir = Path(__file__).resolve().parent
    env = os.environ.copy()
    java_home = find_java_home()
    if java_home:
        env["JAVA_HOME"] = java_home
        env["PATH"] = f"{java_home}/bin:" + env.get("PATH", "")

    if reuse_project and (project_dir / "gm1_v11_armcode.gpr").is_file():
        cmd = [
            str(headless),
            str(project_dir),
            "gm1_v11_armcode",
            "-process",
            armcode_bin.name,
            "-noanalysis",
            "-scriptPath",
            str(script_dir),
            "-postScript",
            "ArmcodeSymbolExtractor.java",
            str(raw_json),
            str(decomp_c),
        ]
    else:
        cmd = [
            str(headless),
            str(project_dir),
            "gm1_v11_armcode",
            "-import",
            str(armcode_bin),
            "-overwrite",
            "-processor",
            "ARM:LE:32:v7",
            "-loader",
            "BinaryLoader",
            "-loader-baseAddr",
            "0x00000000",
            "-scriptPath",
            str(script_dir),
            "-postScript",
            "ArmcodeSymbolExtractor.java",
            str(raw_json),
            str(decomp_c),
        ]
    print(f"[extract_gm1_symbols] Running Ghidra analyzeHeadless (JAVA_HOME={env.get('JAVA_HOME')})...")
    subprocess.run(cmd, check=True, env=env)
    return json.loads(raw_json.read_text())


def main() -> int:
    parser = argparse.ArgumentParser(description="Extract GM1 v1.1 symbols via Ghidra Headless")
    parser.add_argument("--decoded-dir", type=Path, default=DEFAULT_DECODED_DIR)
    parser.add_argument("--recipe", type=Path, default=DEFAULT_RECIPE)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--skip-ghidra", action="store_true")
    parser.add_argument("--reuse-project", action="store_true")
    args = parser.parse_args()

    armcode_bin = args.decoded_dir / "03_armcode.decoded.bin"
    program_bin = args.decoded_dir / "00_program.decoded.bin"
    if not armcode_bin.is_file() or not program_bin.is_file():
        print(f"Missing decoded firmware binaries in {args.decoded_dir}", file=sys.stderr)
        return 1

    ghidra_result: dict = {}
    if not args.skip_ghidra:
        headless = find_analyze_headless()
        if headless is None:
            print("Ghidra analyzeHeadless not found; set GHIDRA_HEADLESS.", file=sys.stderr)
            return 1
        ghidra_result = run_ghidra_armcode(
            headless=headless,
            armcode_bin=armcode_bin,
            project_dir=ROOT / "build" / "ghidra_proj",
            raw_json=ROOT / "build" / "ghidra_armcode_raw.json",
            decomp_c=ROOT / "build" / "ghidra_armcode_decompiled.c",
            reuse_project=args.reuse_project,
        )

    symbols = {
        "target_hardware": "Panasonic Lumix DMC-GM1 (GM1__V11.bin)",
        "code_caves": {
            "armcode_03": find_code_caves(armcode_bin, base_addr=0x00000000),
            "program_00": find_code_caves(program_bin, base_addr=0x40000000),
        },
        "upstream_lut_patch": load_upstream_recipe(args.recipe),
        "mn103_research_symbols": load_mn103_research_symbols(
            ROOT / "vendor" / "lumix-firmware-research" / "research"
        ),
        "ghidra_armcode": ghidra_result,
    }

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(symbols, indent=2) + "\n")
    print(f"[extract_gm1_symbols] Wrote {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
