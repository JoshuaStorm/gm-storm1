#!/usr/bin/env python3
"""Day-1 Safe Hardware Bring-Up CLI for Panasonic Lumix DMC-GM1.

Wraps `vendor/lumix-firmware-research` read-only Service-USB probes and
verifies firmware checksums before staging `GM1__V11.bin` to an SD card.
"""
from __future__ import annotations

import argparse
import hashlib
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
            crc = verify_v2_crc32(path)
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


def cmd_stage_sd(sd_root: Path, fw_path: Path, dry_run: bool) -> int:
    if not fw_path.is_file():
        print(f"Missing firmware image: {fw_path}", file=sys.stderr)
        return 1
    crc = verify_v2_crc32(fw_path)
    if not sd_root.is_dir():
        print(f"SD mount path is not a directory: {sd_root}", file=sys.stderr)
        return 1

    dst_fw = sd_root / "GM1__V11.bin"
    lut_custom_dir = sd_root / "PRIVATE" / "LUMIX" / "LUTS" / "CUSTOM"
    if dry_run:
        print(f"[dry-run] Would copy {fw_path} (CRC32=0x{crc:08x}) -> {dst_fw}")
        print(f"[dry-run] Would create {lut_custom_dir}")
    else:
        shutil.copy2(fw_path, dst_fw)
        lut_custom_dir.mkdir(parents=True, exist_ok=True)
        verify_v2_crc32(dst_fw)
        print(f"[ OK ] Staged {dst_fw} (CRC32=0x{crc:08x}) and {lut_custom_dir}")

    print(
        "\n--- Physical DMC-GM1 Flashing Checklist ---\n"
        "1. Confirm body is DMC-GM1 (NOT GM1S) with a FULLY CHARGED battery.\n"
        "2. Confirm read-only Service-USB backup hashes match:\n"
        f"     program : {EXPECTED_MAIN_SHA256}\n"
        f"     program2: {EXPECTED_SEC_SHA256}\n"
        "3. Apply temporary Service-USB policy toggle via vendor/lumix-firmware-research/apps/lumix_updater.\n"
        "4. Unplug USB without powering off, insert FAT32 SD card, press Playback, confirm update.\n"
        "5. Hold Fn1 / Wi-Fi at any time after boot to toggle StockFallbackMode.\n"
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Day-1 safe hardware bring-up for DMC-GM1")
    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("preflight", help="Verify offline firmware & tool prerequisites")

    p_probe = sub.add_parser("probe", help="Run read-only Service-USB inspect/settings/window probes")
    p_probe.add_argument("--dry-run", action="store_true")

    p_bak = sub.add_parser("backup", help="Run paced read-only program/secondary USB backup")
    p_bak.add_argument("--dry-run", action="store_true")

    p_stage = sub.add_parser("stage-sd", help="Verify & stage GM1__V11.bin to camera-formatted SD")
    p_stage.add_argument("sd_root", type=Path)
    p_stage.add_argument("--fw", type=Path, default=DIST_FW)
    p_stage.add_argument("--dry-run", action="store_true")

    args = parser.parse_args()
    if args.cmd == "preflight":
        return cmd_preflight()
    if args.cmd == "probe":
        return run_probe_steps(["inspect", "settings", "window"], dry_run=args.dry_run)
    if args.cmd == "backup":
        return run_probe_steps(["program", "secondary"], dry_run=args.dry_run)
    if args.cmd == "stage-sd":
        return cmd_stage_sd(args.sd_root, args.fw, dry_run=args.dry_run)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
