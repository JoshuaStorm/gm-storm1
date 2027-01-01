#!/usr/bin/env python3
"""Read-only Service-USB hardware ground-truth snapshot & diff tool for DMC-GM1 co-sim.

Wraps `build/debug_usb_peek` (read-only macOS IOKit USB `04da:2370` Service Mode peek) to
capture structured RAM/MMIO snapshots under gitignored `build/hw_snapshot/<profile>/`,
decode GM-STORM1 shared SDRAM mailboxes & UniPhier hardware tables, check SDRAM bank
aliasing (`0x9xxx` vs `0xBxxx` vs `0x1xxx`), and diff two profiles (e.g. `histo_off` vs
`histo_on`, `mode_p` vs `mode_m`, `af_idle` vs `af_lock`, `pre_snap` vs `post_snap`).

Examples:
    # Capture a full hardware snapshot (camera in Service Mode, USB connected)
    .venv/bin/python3 tools/cosim/capture_hw_snapshot.py snapshot post_snap

    # Inspect decoded Stage 5 descriptor, SDRAM aliasing, OSD/AE/Memprot tables
    .venv/bin/python3 tools/cosim/capture_hw_snapshot.py inspect post_snap

    # Diff two snapshots to isolate exact changed registers/globals
    .venv/bin/python3 tools/cosim/capture_hw_snapshot.py diff histo_off histo_on
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
PEEK_BIN = ROOT / "build" / "debug_usb_peek"
SNAPSHOT_ROOT = ROOT / "build" / "hw_snapshot"


@dataclass(frozen=True)
class CaptureRegion:
    name: str
    addr: int       # 1 KiB-aligned MN103 address
    blocks_1k: int  # Number of 1024-byte blocks
    group: str      # core | still | aliasing | mmio | osd | ae
    optional: bool = False  # MMIO regions may be blocked by stock USB peek handler


# Curated 1 KiB-aligned GM1 v1.1 hardware capture map
CAPTURE_REGIONS: tuple[CaptureRegion, ...] = (
    # 1. GM-STORM1 shared SDRAM mailboxes (0xB31FEC00..0xB31FF400: OSD1, INPUT_MBOX, STILL_DESC, IPC_MAILBOX)
    CaptureRegion("storm1_mbox", 0xB31FEC00, 2, "core"),
    # 2. Live AE/EV/Constant Preview/Mode/ISO/Manual TV-AV globals
    CaptureRegion("ae_live_fc400", 0x700FC400, 2, "ae"),        # 0x700FC70E..724 live TV/AV/ISO/meter, 0x700FC960 apply
    CaptureRegion("mode_globals_101000", 0x70101000, 2, "ae"),  # 0x70101224 mode, 0x70101252 style, 0x7010156C ConstPrev
    CaptureRegion("ae_manual_102800", 0x70102800, 2, "ae"),     # 0x70102AFA EV, 0x70102B1C ISO idx, 0x70102CE0/2 manual AV/TV
    CaptureRegion("lens_av_264c00", 0x70264C00, 1, "ae"),       # 0x70264F00 lens AV
    # 3. Electronic level & Panasonic OSD Layer 0/1 descriptors
    CaptureRegion("level_and_osd_92d800", 0x7092D800, 2, "osd"),  # 0x7092DAA0/DAC8 level
    CaptureRegion("osd_state_92e800", 0x7092E800, 2, "osd"),      # 0x7092EBD4/EBEC/EC1C/EC20 OSD compositor state
    CaptureRegion("osd_planes_2a5000", 0x702A5000, 2, "osd"),     # 0x702A5194/52DC/52E0/5320 Layer 0/1 structs
    # 4. Stage 5 still capture SDRAM bank aliasing probe (first 1 KiB of 0x92000000/0x93800000 across 0x9/0xB/0x1)
    CaptureRegion("still_9200_bank9", 0x92000000, 1, "aliasing", optional=True),
    CaptureRegion("still_b200_bankb", 0xB2000000, 1, "aliasing", optional=True),
    CaptureRegion("still_1200_bank1", 0x12000000, 1, "aliasing", optional=True),
    CaptureRegion("still_9380_bank9", 0x93800000, 1, "aliasing", optional=True),
    CaptureRegion("still_b380_bankb", 0xB3800000, 1, "aliasing", optional=True),
    CaptureRegion("still_1380_bank1", 0x13800000, 1, "aliasing", optional=True),
    # 5. Hardware MMIO (UniPhier 2 MiB SDRAM firewall + AVIO display plane registers)
    CaptureRegion("mmio_memprot_9c02a000", 0x9C02A000, 1, "mmio", optional=True),
    CaptureRegion("mmio_avio_9c016c00", 0x9C016C00, 1, "mmio", optional=True),
)


def decode_storm1_mbox(raw: bytes) -> dict:
    """Decode `0xB31FEC00..0xB31FF400` (2 KiB) into structured OSD1, INPUT_MBOX, STILL_DESC, IPC_MAILBOX."""
    if len(raw) < 0x440:
        return {"error": f"short buffer ({len(raw)} B)"}

    def u32s(off: int, n: int) -> tuple[int, ...]:
        return struct.unpack_from(f"<{n}I", raw, off)

    osd = u32s(0x040, 16)       # 0xB31FEC40
    inp = u32s(0x0C0, 16)       # 0xB31FECC0
    s5 = u32s(0x100, 16)        # 0xB31FED00
    ipc = u32s(0x400, 16)       # 0xB31FF000
    return {
        "osd_desc_0xB31FEC40": {
            "magic": f"0x{osd[0]:08x}",
            "output": osd[1],
            "plane": osd[2],
            "src_addr": f"0x{osd[3]:08x}",
            "stride": osd[4],
            "w": osd[7],
            "h": osd[8],
            "photo_style": osd[9],
            "tv_raw": osd[10] & 0xFFFF,
            "av_raw": (osd[10] >> 16) & 0xFFFF,
            "iso_direct": osd[11] & 0xFFFF,
            "meter_thirds": struct.unpack("<h", struct.pack("<H", (osd[11] >> 16) & 0xFFFF))[0],
            "lens_av": osd[12] & 0xFFFF,
            "ev_plus1": osd[13] & 0xFF,
            "iso_idx": (osd[13] >> 8) & 0xFF,
            "mode": (osd[13] >> 16) & 0xFF,
            "level_ready": (osd[13] >> 24) & 0xFF,
        },
        "input_mbox_0xB31FECC0": {
            "shell_active": inp[0],
            "key_code": f"0x{inp[1]:08x}",
            "key_seq": inp[2],
            "hud_focus": inp[12],
            "save_req": f"0x{inp[13]:08x}",
            "save_ack": f"0x{inp[14]:08x}",
        },
        "still_desc_0xB31FED00": {
            "magic": f"0x{s5[0]:08x}",
            "src_y": f"0x{s5[1]:08x}",
            "y_stride": s5[2],
            "width": s5[3],
            "height": s5[4],
            "format_u16": s5[5] & 0xFFFF,
            "photo_style": s5[6],
            "done_magic": f"0x{s5[7]:08x}",
            "cnt_90": s5[8],
            "cnt_21090": s5[9],
            "cnt_91": s5[10],
            "status": s5[11],
            "src_uv": f"0x{s5[12]:08x}",
            "uv_stride": s5[13],
            "stages": f"0x{s5[14]:08x}",
        },
        "ipc_mailbox_0xB31FF000": {
            "reply_status": ipc[0],
            "ready_magic": f"0x{ipc[1]:08x}",
            "sd_loaded": ipc[3],
            "active_bank": ipc[7],
            "sd_ckpt": ipc[8],
        },
    }


def decode_memprot_table(raw: bytes) -> dict:
    """Decode `0x9C02_A000..0x9C02_A400` UniPhier 2 MiB SDRAM protection registers."""
    if len(raw) < 0x246:
        return {"error": f"short buffer ({len(raw)} B)"}
    entries = struct.unpack_from("<128H", raw, 0)
    locked = [i for i, v in enumerate(entries) if (v & 0x0100) != 0]
    nonzero = {str(i): f"0x{v:04x}" for i, v in enumerate(entries) if v != 0}
    return {
        "bank_sel_0x200": struct.unpack_from("<H", raw, 0x200)[0],
        "commit_key_0x240": f"0x{struct.unpack_from('<H', raw, 0x240)[0]:04x}",
        "unlock_key_0x242": f"0x{struct.unpack_from('<H', raw, 0x242)[0]:04x}",
        "locked_pages_bit8": locked,
        "nonzero_count": len(nonzero),
        "sample_pages_16_31": {str(i): f"0x{entries[i]:04x}" for i in range(16, 32)},
    }


def analyze_aliasing(snap_dir: Path) -> dict:
    """Compare `0x92000000`/`0xB2000000`/`0x12000000` and `0x93800000`/`0xB3800000`/`0x13800000`."""
    report: dict = {}
    for label, names in (
        ("fullres_0x02000000", ("still_9200_bank9", "still_b200_bankb", "still_1200_bank1")),
        ("screennail_0x03800000", ("still_9380_bank9", "still_b380_bankb", "still_1380_bank1")),
    ):
        blobs: dict[str, bytes] = {}
        for n in names:
            p = snap_dir / f"{n}.bin"
            if p.is_file():
                blobs[n] = p.read_bytes()
        hashes = {n: hashlib.sha256(b).hexdigest()[:16] for n, b in blobs.items()}
        first16 = {n: b[:16].hex() for n, b in blobs.items()}
        off40 = {n: b[0x40:0x50].hex() for n, b in blobs.items() if len(b) >= 0x50}
        pairs: dict[str, bool] = {}
        keys = list(blobs.keys())
        for i in range(len(keys)):
            for j in range(i + 1, len(keys)):
                pairs[f"{keys[i]}=={keys[j]}"] = blobs[keys[i]] == blobs[keys[j]]
        report[label] = {"sha256_16": hashes, "first16": first16, "at_0x40": off40, "equal_pairs": pairs}
    return report


def diff_snapshots(dir_a: Path, dir_b: Path) -> dict:
    """Compute byte/word diffs across all shared `.bin` regions of two snapshots."""
    meta_a = json.loads((dir_a / "manifest.json").read_text())
    meta_b = json.loads((dir_b / "manifest.json").read_text())
    reg_a = {r["name"]: r for r in meta_a["regions"] if r["ok"]}
    reg_b = {r["name"]: r for r in meta_b["regions"] if r["ok"]}
    diffs: dict[str, list[dict]] = {}
    for name in sorted(set(reg_a) & set(reg_b)):
        ba = (dir_a / f"{name}.bin").read_bytes()
        bb = (dir_b / f"{name}.bin").read_bytes()
        if ba == bb:
            continue
        base = int(reg_a[name]["addr"], 16)
        changes: list[dict] = []
        # Report 32-bit aligned word diffs for readability
        for off in range(0, min(len(ba), len(bb)), 4):
            wa = struct.unpack_from("<I", ba, off)[0]
            wb = struct.unpack_from("<I", bb, off)[0]
            if wa != wb:
                changes.append(
                    {
                        "addr": f"0x{base + off:08x}",
                        "offset": f"+0x{off:03x}",
                        "before": f"0x{wa:08x}",
                        "after": f"0x{wb:08x}",
                    }
                )
        diffs[name] = changes
    return diffs


def cmd_snapshot(args: argparse.Namespace) -> int:
    if not PEEK_BIN.is_file():
        print(f"ERROR: Missing {PEEK_BIN}. Build it with:", file=sys.stderr)
        print("  clang -O2 tools/debug_usb_peek.c -framework IOKit -framework CoreFoundation -o build/debug_usb_peek", file=sys.stderr)
        return 1
    out_dir = SNAPSHOT_ROOT / args.profile
    out_dir.mkdir(parents=True, exist_ok=True)
    groups = set(args.groups.split(",")) if args.groups else None
    manifest_regions: list[dict] = []
    for reg in CAPTURE_REGIONS:
        if groups is not None and reg.group not in groups:
            continue
        out_bin = out_dir / f"{reg.name}.bin"
        cmd = [str(PEEK_BIN), "read", f"0x{reg.addr:08x}", str(reg.blocks_1k), str(out_bin)]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        ok = proc.returncode == 0 and out_bin.is_file() and out_bin.stat().st_size == reg.blocks_1k * 1024
        entry = {
            "name": reg.name,
            "group": reg.group,
            "addr": f"0x{reg.addr:08x}",
            "bytes": reg.blocks_1k * 1024,
            "ok": ok,
        }
        if not ok:
            entry["error"] = (proc.stderr or proc.stdout).strip()[:200]
            if out_bin.exists():
                out_bin.unlink()
            print(f"[SKIP] {reg.name:24s} 0x{reg.addr:08x} ({reg.blocks_1k} KiB): {entry['error']}")
            if not reg.optional and args.strict:
                return 1
        else:
            print(f"[ OK ] {reg.name:24s} 0x{reg.addr:08x} ({reg.blocks_1k} KiB)")
        manifest_regions.append(entry)

    manifest = {
        "profile": args.profile,
        "captured_at": datetime.now(timezone.utc).isoformat(),
        "regions": manifest_regions,
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"\nSaved snapshot to {out_dir}")
    return cmd_inspect(argparse.Namespace(profile=args.profile))


def cmd_inspect(args: argparse.Namespace) -> int:
    snap_dir = SNAPSHOT_ROOT / args.profile
    if not (snap_dir / "manifest.json").is_file():
        print(f"ERROR: No snapshot at {snap_dir}", file=sys.stderr)
        return 1
    summary: dict = {"profile": args.profile}
    mbox_bin = snap_dir / "storm1_mbox.bin"
    if mbox_bin.is_file():
        summary["storm1_mbox"] = decode_storm1_mbox(mbox_bin.read_bytes())
    mp_bin = snap_dir / "mmio_memprot_9c02a000.bin"
    if mp_bin.is_file():
        summary["memprot_9c02a000"] = decode_memprot_table(mp_bin.read_bytes())
    summary["aliasing"] = analyze_aliasing(snap_dir)
    print(json.dumps(summary, indent=2))
    return 0


def cmd_diff(args: argparse.Namespace) -> int:
    dir_a = SNAPSHOT_ROOT / args.profile_a
    dir_b = SNAPSHOT_ROOT / args.profile_b
    diffs = diff_snapshots(dir_a, dir_b)
    if not diffs:
        print(f"No differences between {args.profile_a} and {args.profile_b}.")
        return 0
    for region, changes in diffs.items():
        print(f"=== {region} ({len(changes)} changed words) ===")
        for ch in changes[:64]:
            print(f"  {ch['addr']} ({ch['offset']}): {ch['before']} -> {ch['after']}")
        if len(changes) > 64:
            print(f"  ... ({len(changes) - 64} more)")
    return 0


def main() -> int:
    p = argparse.ArgumentParser(description="DMC-GM1 Read-Only Service-USB Snapshot & Diff Tool")
    sub = p.add_subparsers(dest="cmd", required=True)

    p_snap = sub.add_parser("snapshot", help="Capture hardware snapshot from camera in Service Mode")
    p_snap.add_argument("profile", help="Profile name (e.g. live_idle, histo_on, post_snap, mode_m)")
    p_snap.add_argument("--groups", default=None, help="Comma-separated groups (core,ae,osd,aliasing,mmio)")
    p_snap.add_argument("--strict", action="store_true", help="Fail if any non-optional region fails")
    p_snap.set_defaults(func=cmd_snapshot)

    p_ins = sub.add_parser("inspect", help="Decode and summarize a saved snapshot")
    p_ins.add_argument("profile")
    p_ins.set_defaults(func=cmd_inspect)

    p_diff = sub.add_parser("diff", help="Diff two saved snapshots word-by-word")
    p_diff.add_argument("profile_a")
    p_diff.add_argument("profile_b")
    p_diff.set_defaults(func=cmd_diff)

    args = p.parse_args()
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
