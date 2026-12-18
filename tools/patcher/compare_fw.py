#!/usr/bin/env python3
"""Stock-to-candidate Panasonic v2 firmware comparator & allowlist verifier (P0.3 & P1.5).

Independently verifies the official GM1__V11.bin ECDSA P-256 signature, decrypts every
component in both official and candidate containers via `panasonic-aes5`, inventories all
six official components (including omitted components and the 0x80000-byte `program` tail),
and optionally checks candidate diffs against an explicit byte-range allowlist.

Keep generated reports private under `build/` (never commit private firmware digests/dumps).
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

if __package__:
    from . import build_fw
else:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import build_fw  # type: ignore

COMPONENT_PURPOSES: dict[str, str] = {
    "program": "Primary MN103 main camera RTOS & control firmware (9 MiB official; 0x880000 bank-preserving prefix in candidate)",
    "guires": "UI string, icon, and menu resource bank (11 MiB)",
    "program2": "Secondary MN103 updater, Service-USB & helper program (3.375 MiB)",
    "armcode": "ARMv7-A imaging/DSP coprocessor firmware (3.25 MiB; contains 440 KiB code cave at 0x002d2000)",
    "other": "Auxiliary vendor firmware/data bank (3.5 MiB; omitted by 4-component candidate)",
    "eep": "Default EEPROM/parameter template image (384 KiB; omitted by 4-component candidate)",
}


def verify_official_signature(official_fw: Path, secondary_plain: Path, tmp_dir: Path) -> dict:
    sig_out = tmp_dir / "official_sig.json"
    if sig_out.exists():
        sig_out.unlink()
    verifier = build_fw.VENDOR / "tools" / "panasonic_signature_verify.py"
    subprocess.run(
        [
            sys.executable,
            str(verifier),
            str(official_fw),
            "--secondary",
            str(secondary_plain),
            "--key-model",
            "GM1",
            "--out",
            str(sig_out),
        ],
        check=True,
    )
    report = json.loads(sig_out.read_text(encoding="utf-8"))
    if not (report.get("independent_math_valid", False) and report.get("openssl_valid", False)):
        raise ValueError("Official GM1__V11.bin ECDSA P-256 signature verification failed!")
    return report


def diff_byte_ranges(a: bytes, b: bytes, max_ranges: int = 128) -> tuple[int, list[dict]]:
    """Returns `(total_changed_bytes, contiguous_ranges)` over `min(len(a), len(b))`."""
    n = min(len(a), len(b))
    ranges: list[dict] = []
    total = 0
    in_run = False
    run_start = 0
    for i in range(n):
        if a[i] != b[i]:
            total += 1
            if not in_run:
                in_run = True
                run_start = i
        elif in_run:
            if len(ranges) < max_ranges:
                ranges.append({"start": f"0x{run_start:08x}", "end": f"0x{i:08x}", "bytes": i - run_start})
            in_run = False
    if in_run and len(ranges) < max_ranges:
        ranges.append({"start": f"0x{run_start:08x}", "end": f"0x{n:08x}", "bytes": n - run_start})
    return total, ranges


def _inspect_header(raw: bytes) -> dict:
    stored_crc = struct.unpack_from("<I", raw, 0x40)[0]
    calc_crc = zlib.crc32(raw[0x200:]) & 0xFFFFFFFF
    if stored_crc != calc_crc:
        raise ValueError(f"Outer CRC32 mismatch: stored=0x{stored_crc:08x} calc=0x{calc_crc:08x}")
    ver_lo, ver_hi = struct.unpack_from("<HH", raw, 0x1C)
    marker = raw[0x200:0x20C]
    sig_nonzero = any(raw[0x220:0x260])
    comp_count = struct.unpack_from("<I", raw, 0x2E8)[0]
    return {
        "bytes": len(raw),
        "sha256": build_fw.sha256_hex(raw),
        "outer_crc32": f"0x{stored_crc:08x}",
        "version_fields": [f"0x{ver_lo:04x}", f"0x{ver_hi:04x}"],
        "inner_marker_first_byte": f"0x{marker[0]:02x}",
        "signed_marker_present": marker[:9] == b"panasonic",
        "signature_bytes_nonzero": sig_nonzero,
        "component_count": comp_count,
    }


def _decrypt_all_components(
    container_path: Path,
    raw: bytes,
    *,
    allow_unsigned: bool,
    tmp_dir: Path,
    tag: str,
) -> tuple[dict[str, dict], dict[str, bytes]]:
    sys.path.insert(0, str(build_fw.VENDOR / "tools"))
    from panasonic_upd import parse  # type: ignore

    entries = parse(raw, expected_model="GM1", allow_unsigned=allow_unsigned)
    seen: set[str] = set()
    by_name: dict[str, dict] = {}
    plains: dict[str, bytes] = {}
    for entry in entries:
        name = entry["name"]
        if name in seen:
            raise ValueError(f"Duplicate component entry {name!r} in {container_path}")
        seen.add(name)
        dec = build_fw.decrypt_component(
            container_path,
            entry["field16_hex"],
            int(entry["file_offset"]),
            int(entry["size"]),
            tmp_dir / f"{tag}_{name}.dec.bin",
        )
        if build_fw.sha256_hex(dec) != entry["field32_hex"]:
            raise ValueError(f"Decrypted SHA-256 mismatch for {name!r} in {container_path}")
        by_name[name] = entry
        plains[name] = dec
    return by_name, plains


def compare_stock_to_candidate(
    official_fw: Path,
    candidate_fw: Path,
    *,
    out_report: Path | None = None,
    verify_signature: bool = True,
) -> dict:
    official_raw = official_fw.read_bytes()
    if build_fw.sha256_hex(official_raw) != build_fw.OFFICIAL_SHA256:
        raise ValueError("Official GM1__V11.bin SHA-256 mismatch")
    cand_raw = candidate_fw.read_bytes()

    off_hdr = _inspect_header(official_raw)
    cand_hdr = _inspect_header(cand_raw)

    with tempfile.TemporaryDirectory(prefix="gm1-compare-fw-") as td:
        tmp = Path(td)
        off_entries, off_plains = _decrypt_all_components(
            official_fw, official_raw, allow_unsigned=False, tmp_dir=tmp, tag="official"
        )
        sig_report = None
        if verify_signature:
            sec_path = tmp / "official_program2.dec.bin"
            sec_path.write_bytes(off_plains["program2"])
            sig_report = verify_official_signature(official_fw, sec_path, tmp)

        cand_entries, cand_plains = _decrypt_all_components(
            candidate_fw, cand_raw, allow_unsigned=True, tmp_dir=tmp, tag="candidate"
        )

    # Reject any unexpected component names or destination mismatches in candidate.
    for name, c_entry in cand_entries.items():
        if name not in off_entries:
            raise ValueError(f"Candidate contains unexpected component {name!r}")
        if c_entry["destination_offset_candidate"] != off_entries[name]["destination_offset_candidate"]:
            raise ValueError(f"Candidate destination mismatch for {name!r}")

    inventory: list[dict] = []
    omitted: list[str] = []
    for name, o_entry in off_entries.items():
        o_plain = off_plains[name]
        c_entry = cand_entries.get(name)
        c_plain = cand_plains.get(name)
        if c_entry is None or c_plain is None:
            omitted.append(name)
            inventory.append(
                {
                    "name": name,
                    "purpose": COMPONENT_PURPOSES.get(name, "Unknown"),
                    "present_in_official": True,
                    "present_in_candidate": False,
                    "destination": f"0x{o_entry['destination_offset_candidate']:08x}",
                    "official_bytes": len(o_plain),
                    "candidate_bytes": 0,
                    "official_sha256": build_fw.sha256_hex(o_plain),
                    "candidate_sha256": None,
                    "changed_bytes": len(o_plain),
                    "changed_ranges": [],
                }
            )
            continue

        changed_bytes, changed_ranges = diff_byte_ranges(o_plain, c_plain)
        item = {
            "name": name,
            "purpose": COMPONENT_PURPOSES.get(name, "Unknown"),
            "present_in_official": True,
            "present_in_candidate": True,
            "destination": f"0x{o_entry['destination_offset_candidate']:08x}",
            "official_bytes": len(o_plain),
            "candidate_bytes": len(c_plain),
            "length_delta_bytes": len(c_plain) - len(o_plain),
            "official_sha256": build_fw.sha256_hex(o_plain),
            "candidate_sha256": build_fw.sha256_hex(c_plain),
            "changed_bytes": changed_bytes,
            "changed_ranges": changed_ranges,
        }
        if name == "program" and len(c_plain) < len(o_plain):
            tail = o_plain[len(c_plain):]
            item["omitted_tail"] = {
                "start": f"0x{len(c_plain):08x}",
                "end": f"0x{len(o_plain):08x}",
                "bytes": len(tail),
                "official_tail_all_ff": all(b == 0xFF for b in tail),
            }
        inventory.append(item)

    report = {
        "official": off_hdr,
        "candidate": cand_hdr,
        "official_signature_verified": bool(
            sig_report
            and sig_report.get("independent_math_valid")
            and sig_report.get("openssl_valid")
        ),
        "omitted_components": omitted,
        "components": inventory,
        "all_components_independently_decrypted": True,
    }
    if out_report is not None:
        out_report.parent.mkdir(parents=True, exist_ok=True)
        out_report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def check_allowlist(
    report: dict,
    allowed_ranges: dict[str, list[tuple[int, int]]],
    *,
    allowed_omissions: set[str] | None = None,
) -> None:
    """Asserts that every byte difference in `report` falls inside `allowed_ranges`."""
    omissions_ok = allowed_omissions or set()
    for comp in report["components"]:
        name = comp["name"]
        if not comp["present_in_candidate"]:
            if name not in omissions_ok:
                raise ValueError(f"Component {name!r} omitted without allowlist permission")
            continue
        if comp.get("length_delta_bytes", 0) != 0 and name not in omissions_ok:
            raise ValueError(f"Component {name!r} length changed ({comp['length_delta_bytes']} B) without allowlist")
        if comp["changed_bytes"] == 0:
            continue
        spans = allowed_ranges.get(name, [])
        if not spans:
            raise ValueError(f"Unexpected changes in component {name!r}: {comp['changed_bytes']} B")
        for r in comp["changed_ranges"]:
            rs = int(r["start"], 16)
            re = int(r["end"], 16)
            if not any(as_ <= rs and re <= ae for as_, ae in spans):
                raise ValueError(
                    f"Component {name!r} changed range 0x{rs:08x}..0x{re:08x} outside allowlist {spans}"
                )


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare official GM1__V11.bin to a candidate container")
    parser.add_argument("--official", type=Path, default=build_fw.OFFICIAL_FW)
    parser.add_argument("--candidate", type=Path, default=build_fw.DEFAULT_OUT_DIR / "GM1__V11.bin")
    parser.add_argument("--out", type=Path, default=build_fw.ROOT / "build" / "stock_vs_candidate_report.json")
    args = parser.parse_args()
    report = compare_stock_to_candidate(args.official, args.candidate, out_report=args.out)
    print(
        f"[compare_fw] Wrote {args.out}: sig_ok={report['official_signature_verified']}, "
        f"omitted={report['omitted_components']}"
    )
    for c in report["components"]:
        print(
            f"  {c['name']:10s} | present={str(c['present_in_candidate']):5s} | "
            f"dest={c['destination']} | off={c['official_bytes']:>10,} | "
            f"cand={c['candidate_bytes']:>10,} | changed={c['changed_bytes']:>8,} B"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
