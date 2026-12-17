#!/usr/bin/env python3
"""Day-1 Safe Hardware Bring-Up CLI for Panasonic Lumix DMC-GM1.

Wraps `vendor/lumix-firmware-research` read-only Service-USB probes and
verifies firmware checksums before staging `GM1__V11.bin` to an SD card.
"""
from __future__ import annotations

import argparse
import hashlib
import json
if __package__:
    from . import evidence
else:
    import evidence
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import zlib

ROOT = Path(__file__).resolve().parents[2]
VENDOR = ROOT / "vendor" / "lumix-firmware-research"
USB_PROBE = VENDOR / "tools" / "run_gm1_usb_probe.sh"
OFFICIAL_FW = ROOT / "firmware" / "official-gm1-v11" / "GM1__V11.bin"
DIST_FW = ROOT / "build" / "dist" / "GM1__V11.bin"

OFFICIAL_SHA256 = "3e8b4aab23f79db160cd016af0e466011f047add07bb7441c642f6b70df30d90"
EXPECTED_MAIN_SHA256 = "a96fb6da618b33207db0d357ac5e2513583aaa71dd01df44bed498e63992fabe"
EXPECTED_SEC_SHA256 = "7e8c7d96a95a505d5500fafbd076a56e95f27267708c1f02deb2606fcd304968"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def verify_v2_crc32(fw_path: Path) -> int:
    raw = fw_path.read_bytes()
    if len(raw) < 0x1000:
        raise ValueError(f"{fw_path} too small to be a Panasonic v2 firmware container")
    stored = struct.unpack_from("<I", raw, 0x40)[0]
    calc = zlib.crc32(raw[0x200:]) & 0xFFFFFFFF
    if stored != calc:
        raise ValueError(f"CRC32 mismatch on {fw_path}: stored=0x{stored:08x} calc=0x{calc:08x}")
    return stored


def verify_build(firmware: Path) -> None:
    manifest = json.loads(firmware.with_name("manifest.json").read_text())
    if (manifest["model"] != "DMC-GM1" or manifest["output_sha256"] != sha256_file(firmware)
            or manifest["arm_payload"]["sha256"] != sha256_file(ROOT / "build/gm1-payload.bin")):
        raise ValueError("Build manifest, firmware or current ARM payload mismatch. Rebuild the package.")


def cmd_preflight() -> int:
    checks = [
        ("Official GM1__V11.bin", OFFICIAL_FW, OFFICIAL_SHA256),
        ("Service-USB probe script", USB_PROBE, None),
        ("Built GM-STORM1 GM1__V11.bin", DIST_FW, None),
    ]
    ok = True
    for label, path, expected_sha in checks:
        if not path.is_file():
            print(f"[FAIL] {label}: missing ({path})")
            ok = False
            continue
        if expected_sha is not None:
            got = sha256_file(path)
            if got != expected_sha:
                print(f"[FAIL] {label}: SHA-256 mismatch ({got})")
                ok = False
                continue
        if path == DIST_FW:
            try:
                verify_build(path)
                crc = verify_v2_crc32(path)
            except (OSError, KeyError, ValueError, TypeError) as exc:
                print(f"[FAIL] {label}: {exc}")
                ok = False
                continue
            print(f"[ OK ] {label}: {path.stat().st_size:,} bytes, CRC32=0x{crc:08x}")
        else:
            print(f"[ OK ] {label}: {path}")
    return 0 if ok else 1


def run_probe_steps(steps: list[str], dry_run: bool) -> int:
    if not USB_PROBE.is_file():
        print(f"Missing {USB_PROBE}", file=sys.stderr)
        return 1
    for step in steps:
        cmd = ["sh", str(USB_PROBE), step]
        if dry_run:
            print(f"[dry-run] (cwd={VENDOR}) {' '.join(cmd)}")
        else:
            print(f"[bringup] Running: {' '.join(cmd)}")
            subprocess.run(cmd, cwd=VENDOR, check=True)
    return 0


def verify_staged_recipes(sd_root: Path) -> tuple[int, bool]:
    """Verifies staged `.cube` files have valid `LUT_3D_SIZE` headers and `STORM1_CFG.BIN` CRC32."""
    luts_dir = sd_root / "PRIVATE" / "LUMIX" / "LUTS"
    cube_count = 0
    if luts_dir.is_dir():
        for p in sorted(luts_dir.glob("*.cube")):
            head = p.read_text(encoding="utf-8", errors="replace")[:512]
            if "LUT_3D_SIZE" not in head:
                raise ValueError(f"Invalid .cube header in {p}")
            cube_count += 1
    cfg_path = luts_dir / "STORM1_CFG.BIN"
    cfg_ok = False
    if cfg_path.is_file():
        raw = cfg_path.read_bytes()
        if len(raw) != 512 or raw[:5] != b"STM1\x01":
            raise ValueError("Invalid STORM1_CFG.BIN size, magic or version")
        else:
            stored_crc = struct.unpack_from("<I", raw, len(raw) - 4)[0]
            calc_crc = zlib.crc32(raw[:-4]) & 0xFFFFFFFF
            if stored_crc != calc_crc:
                raise ValueError(
                    f"STORM1_CFG.BIN CRC32 mismatch: stored=0x{stored_crc:08x} calc=0x{calc_crc:08x}"
                )
            cfg_ok = True
    return cube_count, cfg_ok


def cmd_stage_sd(
    sd_root: Path,
    fw_path: Path,
    dry_run: bool,
    with_recipes: bool = False,
) -> int:
    if not fw_path.is_file():
        print(f"Missing firmware image: {fw_path}", file=sys.stderr)
        return 1
    if fw_path.resolve() == DIST_FW.resolve():
        verify_build(fw_path)
    crc = verify_v2_crc32(fw_path)
    if not sd_root.is_dir():
        print(f"SD mount path is not a directory: {sd_root}", file=sys.stderr)
        return 1

    dst_fw = sd_root / "GM1__V11.bin"
    lut_custom_dir = sd_root / "PRIVATE" / "LUMIX" / "LUTS" / "CUSTOM"
    if dry_run:
        print(f"[dry-run] Would copy {fw_path} (CRC32=0x{crc:08x}) -> {dst_fw}")
        print(f"[dry-run] Would create {lut_custom_dir}")
        if with_recipes:
            print(f"[dry-run] Would export 15 curated .cube recipes + STORM1_CFG.BIN into {sd_root}")
    else:
        shutil.copy2(fw_path, dst_fw)
        lut_custom_dir.mkdir(parents=True, exist_ok=True)
        verify_v2_crc32(dst_fw)
        if with_recipes:
            sim_bin = ROOT / "target" / "release" / "gm1-sim"
            if not sim_bin.is_file():
                sim_bin = ROOT / "target" / "debug" / "gm1-sim"
            if not sim_bin.is_file():
                raise FileNotFoundError(
                    "gm1-sim binary not built; run `cargo build -p gm1-sim --release` first"
                )
            subprocess.run(
                [str(sim_bin), "--headless", "--export-sd", str(sd_root)],
                cwd=ROOT,
                check=True,
            )
            cubes, cfg_ok = verify_staged_recipes(sd_root)
            print(
                f"[ OK ] Staged {cubes} verified .cube recipes + STORM1_CFG.BIN (crc_ok={cfg_ok})"
            )
        print(f"[ OK ] Staged {dst_fw} (CRC32=0x{crc:08x}) and {lut_custom_dir}")

    print("Staging only. Device recovery and stock callback bindings remain unverified. "
          "Do not install this image. See docs/BRINGUP.md.")
    return 0


def inspect_window_dump(window_path: Path, base_addr: int = 0x30000000) -> dict:
    """Scans a Service-USB `window` RAM dump for Day-1 runtime pointers:
    - 4 KiB-aligned `720×480×4` ARGB8888 OSD framebuffer candidates (`0xFFxxxxxx` alpha density)
    - Runtime ASCII markers (`STR1`, `TOUCH RELEASE`, `KEY RELEASED`, `pool10`)
    """
    raw = window_path.read_bytes()
    size = len(raw)

    markers_to_find = [b"STR1", b"TOUCH RELEASE", b"KEY RELEASED", b"pool10"]
    markers: dict[str, list[str]] = {}
    for m in markers_to_find:
        hits: list[str] = []
        start = 0
        while len(hits) < 8:
            idx = raw.find(m, start)
            if idx < 0:
                break
            hits.append(f"0x{base_addr + idx:08x}")
            start = idx + 1
        if hits:
            markers[m.decode("ascii")] = hits

    # Scan 4 KiB-aligned offsets for high opaque-alpha (0xFF) ARGB8888 720-pixel scanlines
    osd_candidates: list[dict] = []
    stride_bytes = 720 * 4
    sample_span = stride_bytes * 4  # check 4 consecutive scanlines
    for off in range(0, max(0, size - sample_span + 1), 0x1000):
        # Sample every 16th pixel across 4 scanlines (180 samples)
        opaque = 0
        non_zero_rgb = 0
        total = 0
        for p in range(off, off + sample_span, 64):
            alpha = raw[p + 3]
            if alpha == 0xFF:
                opaque += 1
                if raw[p] or raw[p + 1] or raw[p + 2]:
                    non_zero_rgb += 1
            total += 1
        if total > 0 and opaque >= int(total * 0.75) and non_zero_rgb >= int(total * 0.10):
            osd_candidates.append(
                {
                    "arm_addr": f"0x{base_addr + off:08x}",
                    "file_offset": f"0x{off:08x}",
                    "opaque_pct": round(100.0 * opaque / total, 1),
                }
            )
            if len(osd_candidates) >= 8:
                break

    return {
        "file": str(window_path),
        "bytes": size,
        "base_addr": f"0x{base_addr:08x}",
        "osd_fb_candidates": osd_candidates,
        "markers": markers,
    }


def cmd_inspect_window(window_path: Path, base_addr: int) -> int:
    if not window_path.is_file():
        print(f"Missing window dump: {window_path}", file=sys.stderr)
        return 1
    report = inspect_window_dump(window_path, base_addr=base_addr)
    print(f"[inspect-window] {report['file']} ({report['bytes']:,} B @ {report['base_addr']})")
    print(f"  OSD ARGB8888 FB candidates ({len(report['osd_fb_candidates'])}):")
    for c in report["osd_fb_candidates"]:
        print(f"    - {c['arm_addr']} (off={c['file_offset']}, opaque={c['opaque_pct']}%)")
    print(f"  Runtime markers ({len(report['markers'])} types):")
    for k, v in report["markers"].items():
        print(f"    - {k}: {', '.join(v)}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Day-1 safe hardware bring-up for DMC-GM1")
    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("preflight", help="Verify offline firmware & tool prerequisites")

    p_probe = sub.add_parser("probe", help="Run read-only Service-USB inspect/settings/window probes")
    p_probe.add_argument("--dry-run", action="store_true")

    p_bak = sub.add_parser("backup", help="Run paced read-only program/secondary USB backup")
    p_bak.add_argument("--dry-run", action="store_true")

    verify = sub.add_parser("verify-backup", help="Check complete vendor capture directories offline")
    verify.add_argument("program", type=Path)
    verify.add_argument("secondary", type=Path)
    measure = sub.add_parser("measure", help="Summarize a physical measurement log")
    measure.add_argument("run", type=Path)
    compare = sub.add_parser("compare", help="Compare matched stock and candidate logs offline")
    compare.add_argument("stock", type=Path)
    compare.add_argument("candidate", type=Path)

    p_stage = sub.add_parser("stage-sd", help="Verify & stage GM1__V11.bin to camera-formatted SD")
    p_stage.add_argument("sd_root", type=Path)
    p_stage.add_argument("--fw", type=Path, default=DIST_FW)
    p_stage.add_argument("--with-recipes", action="store_true", help="Also stage 15 curated .cube LUTs + STORM1_CFG.BIN")
    p_stage.add_argument("--dry-run", action="store_true")

    p_ver = sub.add_parser("verify-sd", help="Verify staged GM1__V11.bin CRC32, .cube LUTs & STORM1_CFG.BIN on SD")
    p_ver.add_argument("sd_root", type=Path)

    p_win = sub.add_parser("inspect-window", help="Scan a Service-USB window RAM dump for Day-1 pointers")
    p_win.add_argument("window_bin", type=Path)
    p_win.add_argument("--base-addr", type=lambda s: int(s, 0), default=0x30000000)

    args = parser.parse_args()
    try:
        if args.cmd == "verify-backup":
            if sha256_file(OFFICIAL_FW) != OFFICIAL_SHA256:
                raise ValueError("Official recovery image hash mismatch")
            verifier = VENDOR / "tools/gm1_capture_verify.py"
            reports = [
                evidence.verify_component(verifier, args.program, False, EXPECTED_MAIN_SHA256),
                evidence.verify_component(verifier, args.secondary, True, EXPECTED_SEC_SHA256),
            ]
            print(json.dumps({"official_sha256": OFFICIAL_SHA256, "components": reports,
                              "physical_restore_verified": False}, indent=2))
            return 0
        if args.cmd == "compare":
            print(json.dumps(evidence.compare_runs(args.stock, args.candidate), indent=2))
            return 0
        if args.cmd == "measure":
            print(json.dumps(evidence.measurements(args.run), indent=2))
            return 0
    except subprocess.CalledProcessError as exc:
        parser.error(exc.stderr.strip() or str(exc))
    except (ValueError, KeyError, OSError, TypeError, AttributeError, OverflowError) as exc:
        parser.error(str(exc))
    if args.cmd == "preflight":
        return cmd_preflight()
    if args.cmd == "probe":
        return run_probe_steps(["inspect", "settings", "window"], dry_run=args.dry_run)
    if args.cmd == "backup":
        return run_probe_steps(["program", "secondary"], dry_run=args.dry_run)
    if args.cmd == "stage-sd":
        return cmd_stage_sd(args.sd_root, args.fw, dry_run=args.dry_run, with_recipes=args.with_recipes)
    if args.cmd == "verify-sd":
        fw = args.sd_root / "GM1__V11.bin"
        if not fw.is_file():
            print(f"[FAIL] Missing {fw}", file=sys.stderr)
            return 1
        crc = verify_v2_crc32(fw)
        cubes, cfg_ok = verify_staged_recipes(args.sd_root)
        print(f"[ OK ] {fw}: CRC32=0x{crc:08x}, {cubes} .cube LUTs, STORM1_CFG.BIN valid={cfg_ok}")
        return 0
    if args.cmd == "inspect-window":
        return cmd_inspect_window(args.window_bin, args.base_addr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
