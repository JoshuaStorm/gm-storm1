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
LAST_BUILT_JSON = ROOT / "build" / "last_built.json"

OFFICIAL_SHA256 = "3e8b4aab23f79db160cd016af0e466011f047add07bb7441c642f6b70df30d90"
EXPECTED_MAIN_SHA256 = "a96fb6da618b33207db0d357ac5e2513583aaa71dd01df44bed498e63992fabe"
EXPECTED_SEC_SHA256 = "7e8c7d96a95a505d5500fafbd076a56e95f27267708c1f02deb2606fcd304968"
STOCK_SD_FILENAME = "GM1__V11.bin"
EXPERIMENTAL_SD_FILENAME = "GM1__V11.experimental.bin"
EXPERIMENTAL_RECEIPT_FILENAME = "GM1__V11.experimental.provenance.json"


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


def verify_build(firmware: Path, manifest_path: Path | None = None) -> dict:
    mpath = manifest_path if manifest_path is not None else firmware.with_name("manifest.json")
    if not mpath.is_file():
        raise ValueError(f"Missing build manifest ({mpath}); refusing unverified experimental image.")
    manifest = json.loads(mpath.read_text(encoding="utf-8"))
    fw_sha = sha256_file(firmware)
    if fw_sha == OFFICIAL_SHA256:
        raise ValueError("Official stock image cannot be validated as an experimental build.")
    payload_path = ROOT / "build" / "gm1-payload.bin"
    if not payload_path.is_file():
        raise ValueError(f"Missing current ARM payload ({payload_path}); rebuild before staging.")
    cur_payload_sha = sha256_file(payload_path)
    if (
        manifest.get("model") != "DMC-GM1"
        or manifest.get("output_sha256") != fw_sha
        or manifest.get("arm_payload", {}).get("sha256") != cur_payload_sha
    ):
        raise ValueError("Build manifest, firmware or current ARM payload mismatch. Rebuild the package.")
    return manifest


def verify_firmware_provenance(
    fw_path: Path,
    *,
    expected_sha256: str | None = None,
    kind: str = "auto",
    manifest_path: Path | None = None,
) -> dict:
    """Verifies CRC32 and build/stock provenance independent of source path.

    - `kind="stock"` requires exact match to pinned `OFFICIAL_SHA256`.
    - `kind="experimental"` requires a valid `manifest.json` matching both `fw_path` and
      the current `build/gm1-payload.bin`, and forbids matching `OFFICIAL_SHA256`.
    - `kind="auto"` classifies `OFFICIAL_SHA256` as stock and requires full experimental
      manifest verification for everything else.
    - If `expected_sha256` is supplied, the actual file digest MUST equal it.
    """
    if kind not in ("auto", "stock", "experimental"):
        raise ValueError(f"Invalid firmware kind: {kind!r}")
    if not fw_path.is_file():
        raise FileNotFoundError(f"Missing firmware image: {fw_path}")

    crc = verify_v2_crc32(fw_path)
    actual_sha = sha256_file(fw_path)

    if expected_sha256 is not None:
        exp = expected_sha256.strip().lower()
        if len(exp) != 64 or any(c not in "0123456789abcdef" for c in exp):
            raise ValueError(f"Invalid expected SHA-256 digest: {expected_sha256!r}")
        if actual_sha != exp:
            raise ValueError(
                f"Firmware digest mismatch on {fw_path}: actual={actual_sha} expected={exp}"
            )

    if kind == "stock" or (kind == "auto" and actual_sha == OFFICIAL_SHA256):
        if actual_sha != OFFICIAL_SHA256:
            raise ValueError(
                f"Stock firmware SHA-256 mismatch on {fw_path}: actual={actual_sha} expected={OFFICIAL_SHA256}"
            )
        return {
            "kind": "stock",
            "model": "DMC-GM1",
            "sha256": actual_sha,
            "crc32": f"0x{crc:08x}",
            "target_filename": STOCK_SD_FILENAME,
            "qualified": False,
        }

    manifest = verify_build(fw_path, manifest_path=manifest_path)
    return {
        "kind": "experimental",
        "model": manifest["model"],
        "sha256": actual_sha,
        "crc32": f"0x{crc:08x}",
        "arm_payload_sha256": manifest["arm_payload"]["sha256"],
        "target_filename": EXPERIMENTAL_SD_FILENAME,
        "qualified": False,
    }


def resolve_default_dist_fw() -> Path:
    """Return `DIST_FW` if valid for the current ARM payload, otherwise fall back to
    `build/last_built.json` (written by `build_fw.py` for staged builds like `build/dist_stage6/`)."""
    if DIST_FW.is_file():
        try:
            verify_build(DIST_FW)
            return DIST_FW
        except (OSError, KeyError, ValueError, TypeError):
            pass
    if LAST_BUILT_JSON.is_file():
        try:
            rec = json.loads(LAST_BUILT_JSON.read_text(encoding="utf-8"))
            fw_rel = rec.get("fw_path")
            if isinstance(fw_rel, str):
                candidate = Path(fw_rel)
                if not candidate.is_absolute():
                    candidate = ROOT / candidate
                if candidate.is_file():
                    return candidate
        except (OSError, ValueError, TypeError):
            pass
    return DIST_FW


def cmd_preflight(fw_path: Path | None = None) -> int:
    built_fw = fw_path if fw_path is not None else resolve_default_dist_fw()
    checks = [
        ("Official GM1__V11.bin", OFFICIAL_FW, OFFICIAL_SHA256),
        ("Service-USB probe script", USB_PROBE, None),
        ("Built GM-STORM1 GM1__V11.bin", built_fw, None),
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
        if path == built_fw:
            try:
                manifest = verify_build(path)
                crc = verify_v2_crc32(path)
            except (OSError, KeyError, ValueError, TypeError) as exc:
                print(f"[FAIL] {label}: {exc}")
                ok = False
                continue
            stage_tag = f", stage={manifest['stage']}" if manifest.get("stage") else ""
            print(f"[ OK ] {label}: {path} ({path.stat().st_size:,} bytes, CRC32=0x{crc:08x}{stage_tag})")
        else:
            print(f"[ OK ] {label}: {path}")
    captures_dir = VENDOR / "captures"
    if captures_dir.is_dir():
        print(f"[ OK ] Capture output directory: {captures_dir}")
    else:
        print(f"[INFO] Capture output directory will be created on live probe: {captures_dir}")
    return 0 if ok else 1


def run_probe_steps(steps: list[str], dry_run: bool) -> int:
    if not USB_PROBE.is_file():
        print(f"Missing {USB_PROBE}", file=sys.stderr)
        return 1
    captures_dir = VENDOR / "captures"
    if not dry_run:
        captures_dir.mkdir(parents=True, exist_ok=True)
    for step in steps:
        cmd = ["sh", str(USB_PROBE), step]
        if dry_run:
            print(f"[dry-run] (cwd={VENDOR}) {' '.join(cmd)}")
        else:
            print(f"[bringup] Running: {' '.join(cmd)}")
            subprocess.run(cmd, cwd=VENDOR, check=True)
    return 0


def run_probe_resume(capture_dir: Path, dry_run: bool) -> int:
    if not USB_PROBE.is_file():
        print(f"Missing {USB_PROBE}", file=sys.stderr)
        return 1
    resolved = capture_dir.expanduser().resolve()
    cmd = ["sh", str(USB_PROBE), "resume", str(resolved)]
    if dry_run:
        print(f"[dry-run] (cwd={VENDOR}) {' '.join(cmd)}")
        return 0
    if not resolved.is_dir():
        raise FileNotFoundError(f"Missing incomplete capture directory: {resolved}")
    (VENDOR / "captures").mkdir(parents=True, exist_ok=True)
    print(f"[bringup] Running: {' '.join(cmd)}")
    subprocess.run(cmd, cwd=VENDOR, check=True)
    return 0


FORBIDDEN_DAY1_SD_EXTS = frozenset({".bin", ".upd", ".ahx"})
FORBIDDEN_DAY1_SD_NAMES = frozenset({
    "gm1__v11.bin",
    "gm1__v11.experimental.bin",
    "gm1.upd",
    "gm1e.upd",
    "gm1.ahx",
    "gm1e.ahx",
})


def cmd_check_sd_clean(sd_root: Path) -> int:
    """Verify a Day-1 scratch SD card root has zero camera firmware/updater/loader files."""
    if not sd_root.is_dir():
        raise ValueError(f"SD mount path is not a directory: {sd_root}")
    unsafe: list[str] = []
    for entry in sorted(sd_root.iterdir()):
        if not entry.is_file():
            continue
        low = entry.name.lower()
        if low in FORBIDDEN_DAY1_SD_NAMES or entry.suffix.lower() in FORBIDDEN_DAY1_SD_EXTS:
            unsafe.append(entry.name)
    if unsafe:
        raise ValueError(
            f"Refusing Day-1 scratch card {sd_root}: found firmware/updater files in root: "
            + ", ".join(unsafe)
        )
    print(f"[ OK ] Scratch SD root {sd_root} contains zero camera firmware/updater files.")
    return 0


def cmd_init_run(
    out_path: Path,
    *,
    setup_id: str,
    setup: str,
    firmware_sha256: str = OFFICIAL_SHA256,
) -> int:
    """Write a starter measurement JSON matching docs/BRINGUP.md without overwriting existing files."""
    if not setup_id.strip():
        raise ValueError("setup_id must be non-empty")
    if not setup.strip():
        raise ValueError("setup description must be non-empty")
    fw = firmware_sha256.strip().lower()
    if len(fw) != 64 or any(c not in "0123456789abcdef" for c in fw):
        raise ValueError(f"Invalid firmware SHA-256: {firmware_sha256!r}")
    if out_path.exists():
        raise FileExistsError(f"Refusing to overwrite existing measurement file: {out_path}")
    template = {
        "model": "DMC-GM1",
        "setup_id": setup_id.strip(),
        "setup": setup.strip(),
        "firmware_sha256": fw,
        "presented_us": [],
        "shots_us": [],
        "patches_lab": [],
    }
    out_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = out_path.with_name(f".{out_path.name}.tmp")
    try:
        tmp.write_text(json.dumps(template, indent=2) + "\n", encoding="utf-8")
        tmp.replace(out_path)
    except BaseException:
        if tmp.exists():
            tmp.unlink()
        raise
    print(f"[ OK ] Created measurement template {out_path} (setup_id={template['setup_id']})")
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


def _atomic_copy_file(src: Path, dst: Path) -> None:
    """Copies `src` to `dst` via a sibling temp file; cleans up temp on any error."""
    tmp = dst.with_name(f".{dst.name}.tmp")
    try:
        shutil.copy2(src, tmp)
        tmp.replace(dst)
    except BaseException:
        if tmp.exists():
            try:
                tmp.unlink()
            except OSError:
                pass
        raise


def cmd_stage_sd(
    sd_root: Path,
    fw_path: Path,
    dry_run: bool,
    with_recipes: bool = False,
    *,
    expected_sha256: str | None = None,
    kind: str = "auto",
    manifest_path: Path | None = None,
) -> int:
    if not sd_root.is_dir():
        raise ValueError(f"SD mount path is not a directory: {sd_root}")

    prov = verify_firmware_provenance(
        fw_path,
        expected_sha256=expected_sha256,
        kind=kind,
        manifest_path=manifest_path,
    )
    dst_fw = sd_root / prov["target_filename"]
    if dst_fw.exists():
        raise FileExistsError(
            f"Refusing to overwrite pre-existing destination {dst_fw}; remove it explicitly first."
        )
    if prov["kind"] == "experimental":
        receipt_path = sd_root / EXPERIMENTAL_RECEIPT_FILENAME
        if receipt_path.exists():
            raise FileExistsError(
                f"Refusing to overwrite pre-existing provenance receipt {receipt_path}."
            )
    else:
        receipt_path = None

    lut_custom_dir = sd_root / "PRIVATE" / "LUMIX" / "LUTS" / "CUSTOM"
    if dry_run:
        print(
            f"[dry-run] Verified {prov['kind']} image {fw_path} "
            f"(SHA-256={prov['sha256']}, CRC32={prov['crc32']})"
        )
        print(f"[dry-run] Would copy -> {dst_fw}")
        if receipt_path is not None:
            print(f"[dry-run] Would write provenance receipt -> {receipt_path}")
        print(f"[dry-run] Would create {lut_custom_dir}")
        if with_recipes:
            print(f"[dry-run] Would export 15 curated .cube recipes + STORM1_CFG.BIN into {sd_root}")
    else:
        _atomic_copy_file(fw_path, dst_fw)
        try:
            readback_sha = sha256_file(dst_fw)
            if readback_sha != prov["sha256"]:
                raise ValueError(
                    f"Readback SHA-256 mismatch on {dst_fw}: got={readback_sha} expected={prov['sha256']}"
                )
            verify_v2_crc32(dst_fw)
            if receipt_path is not None:
                tmp_rcpt = receipt_path.with_name(f".{receipt_path.name}.tmp")
                try:
                    tmp_rcpt.write_text(json.dumps(prov, indent=2) + "\n", encoding="utf-8")
                    tmp_rcpt.replace(receipt_path)
                except BaseException:
                    if tmp_rcpt.exists():
                        tmp_rcpt.unlink()
                    raise
        except BaseException:
            if dst_fw.exists():
                dst_fw.unlink()
            if receipt_path is not None and receipt_path.exists():
                receipt_path.unlink()
            raise

        lut_custom_dir.mkdir(parents=True, exist_ok=True)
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
        print(
            f"[ OK ] Staged {prov['kind']} image {dst_fw} "
            f"(SHA-256={prov['sha256']}, CRC32={prov['crc32']}) and {lut_custom_dir}"
        )

    print(
        "Staging integrity check only; does NOT imply device qualification. "
        "Device recovery and stock callback bindings remain unverified. "
        "Do not install an experimental image. See docs/BRINGUP.md."
    )
    return 0


def cmd_verify_sd(
    sd_root: Path,
    *,
    expected_sha256: str | None = None,
    kind: str = "auto",
    manifest_path: Path | None = None,
) -> int:
    """Verifies a staged SD image against an explicit expected digest/provenance."""
    if not sd_root.is_dir():
        raise ValueError(f"SD mount path is not a directory: {sd_root}")
    if kind not in ("auto", "stock", "experimental"):
        raise ValueError(f"Invalid firmware kind: {kind!r}")

    stock_fw = sd_root / STOCK_SD_FILENAME
    exp_fw = sd_root / EXPERIMENTAL_SD_FILENAME
    receipt = sd_root / EXPERIMENTAL_RECEIPT_FILENAME

    if kind == "stock":
        target = stock_fw
    elif kind == "experimental":
        if stock_fw.is_file() and sha256_file(stock_fw) != OFFICIAL_SHA256:
            raise ValueError(
                f"Unsafe experimental image found at camera updater filename {stock_fw}."
            )
        target = exp_fw
    else:
        if exp_fw.is_file() and stock_fw.is_file():
            raise ValueError(
                f"Both {STOCK_SD_FILENAME} and {EXPERIMENTAL_SD_FILENAME} exist on {sd_root}; specify --kind."
            )
        target = exp_fw if exp_fw.is_file() else stock_fw

    if not target.is_file():
        raise FileNotFoundError(f"Missing staged firmware image: {target}")

    actual_sha = sha256_file(target)
    crc = verify_v2_crc32(target)

    if target.name == STOCK_SD_FILENAME:
        if actual_sha != OFFICIAL_SHA256:
            raise ValueError(
                f"Camera updater filename {target} does not match pinned official stock SHA-256 "
                f"(actual={actual_sha}, expected={OFFICIAL_SHA256})."
            )
        if expected_sha256 is not None and actual_sha != expected_sha256.strip().lower():
            raise ValueError(
                f"Readback digest mismatch on {target}: actual={actual_sha} expected={expected_sha256}"
            )
        verified_kind = "stock"
    else:
        # Experimental readback requires explicit expected_sha256 or a manifest matching current payload.
        eff_manifest = manifest_path
        if eff_manifest is None and (DIST_FW.with_name("manifest.json")).is_file():
            eff_manifest = DIST_FW.with_name("manifest.json")
        if expected_sha256 is None and eff_manifest is None:
            raise ValueError(
                "verify-sd on experimental image requires --expected-sha256 or --manifest."
            )
        if eff_manifest is not None:
            verify_build(target, manifest_path=eff_manifest)
        if expected_sha256 is not None:
            exp = expected_sha256.strip().lower()
            if actual_sha != exp:
                raise ValueError(
                    f"Readback digest mismatch on {target}: actual={actual_sha} expected={exp}"
                )
        if receipt.is_file():
            rcpt = json.loads(receipt.read_text(encoding="utf-8"))
            if rcpt.get("sha256") != actual_sha:
                raise ValueError(
                    f"Provenance receipt {receipt} does not match {target} (substituted file detected)."
                )
        verified_kind = "experimental"

    cubes, cfg_ok = verify_staged_recipes(sd_root)
    print(
        f"[ OK ] {target} ({verified_kind}): SHA-256={actual_sha}, CRC32=0x{crc:08x}, "
        f"{cubes} .cube LUTs, STORM1_CFG.BIN valid={cfg_ok}"
    )
    print("Integrity check only; does NOT imply device qualification or recovery readiness.")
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

    p_pre = sub.add_parser("preflight", help="Verify offline firmware & tool prerequisites")
    p_pre.add_argument("--fw", type=Path, default=None, help="Optional built GM1__V11.bin path to verify")

    p_probe = sub.add_parser("probe", help="Run read-only Service-USB inspect/settings/window probes")
    p_probe.add_argument("--step", choices=["inspect", "settings", "window"], default=None,
                         help="Run a single bounded probe step instead of all three")
    p_probe.add_argument("--dry-run", action="store_true")

    p_bak = sub.add_parser("backup", help="Run paced read-only program/secondary USB backup")
    p_bak.add_argument("--step", choices=["program", "secondary"], default=None,
                       help="Run a single paced backup step instead of both")
    p_bak.add_argument("--dry-run", action="store_true")

    p_res = sub.add_parser("resume", help="Resume an interrupted read-only Service-USB capture")
    p_res.add_argument("capture_dir", type=Path)
    p_res.add_argument("--dry-run", action="store_true")

    p_rev = sub.add_parser("check-revision", help="Identify GM1 internal revision (0110 vs 0111) from window/program/32MiB dump")
    p_rev.add_argument("source", type=Path)

    verify = sub.add_parser("verify-backup", help="Check complete vendor capture directories offline")
    verify.add_argument("program", type=Path)
    verify.add_argument("secondary", type=Path)
    verify.add_argument("--profile", choices=["auto", "0110", "0111"], default="auto",
                        help="Expected reviewed GM1 internal profile (default: auto matches 0110 or 0111)")

    p_arch = sub.add_parser("verify-archive", help="Verify two independent offline backup archive copies match byte-for-byte")
    p_arch.add_argument("copy1", type=Path)
    p_arch.add_argument("copy2", type=Path)

    p_clean = sub.add_parser("check-sd-clean", help="Verify a Day-1 scratch SD card root has zero firmware/updater files")
    p_clean.add_argument("sd_root", type=Path)

    p_init = sub.add_parser("init-run", help="Create a starter physical measurement JSON template")
    p_init.add_argument("out", type=Path)
    p_init.add_argument("--setup-id", required=True)
    p_init.add_argument("--setup", required=True)
    p_init.add_argument("--firmware-sha256", default=OFFICIAL_SHA256)

    measure = sub.add_parser("measure", help="Summarize a physical measurement log")
    measure.add_argument("run", type=Path)
    compare = sub.add_parser("compare", help="Compare matched stock and candidate logs offline")
    compare.add_argument("stock", type=Path)
    compare.add_argument("candidate", type=Path)

    p_stage = sub.add_parser("stage-sd", help="Verify provenance & stage firmware to SD (experimental uses non-updater name)")
    p_stage.add_argument("sd_root", type=Path)
    p_stage.add_argument("--fw", type=Path, default=DIST_FW)
    p_stage.add_argument("--expected-sha256", type=str, default=None, help="Explicit expected SHA-256 of the firmware image")
    p_stage.add_argument("--kind", choices=["auto", "stock", "experimental"], default="auto")
    p_stage.add_argument("--manifest", type=Path, default=None, help="Explicit manifest.json path for experimental builds")
    p_stage.add_argument("--with-recipes", action="store_true", help="Also stage 15 curated .cube LUTs + STORM1_CFG.BIN")
    p_stage.add_argument("--dry-run", action="store_true")

    p_ver = sub.add_parser("verify-sd", help="Verify staged SD firmware digest/provenance, CRC32, .cube LUTs & STORM1_CFG.BIN")
    p_ver.add_argument("sd_root", type=Path)
    p_ver.add_argument("--expected-sha256", type=str, default=None, help="Explicit expected SHA-256 of the staged image")
    p_ver.add_argument("--kind", choices=["auto", "stock", "experimental"], default="auto")
    p_ver.add_argument("--manifest", type=Path, default=None, help="Explicit manifest.json path for experimental readback")

    p_win = sub.add_parser("inspect-window", help="Scan a Service-USB window RAM dump for Day-1 pointers")
    p_win.add_argument("window_bin", type=Path)
    p_win.add_argument("--base-addr", type=lambda s: int(s, 0), default=0x30000000)

    args = parser.parse_args()
    try:
        if args.cmd == "check-revision":
            rev = evidence.inspect_program_revision(args.source)
            print(json.dumps(rev, indent=2))
            return 0 if rev["recognized"] else 1
        if args.cmd == "verify-backup":
            if sha256_file(OFFICIAL_FW) != OFFICIAL_SHA256:
                raise ValueError("Official recovery image hash mismatch")
            verifier = VENDOR / "tools/gm1_capture_verify.py"
            verified = evidence.verify_backup_pair(
                verifier, args.program, args.secondary, profile=args.profile
            )
            print(json.dumps({"official_sha256": OFFICIAL_SHA256,
                              "profile": verified["profile"],
                              "components": verified["components"],
                              "physical_restore_verified": False}, indent=2))
            return 0
        if args.cmd == "verify-archive":
            print(json.dumps(evidence.verify_archive_pair(args.copy1, args.copy2), indent=2))
            return 0
        if args.cmd == "check-sd-clean":
            return cmd_check_sd_clean(args.sd_root)
        if args.cmd == "init-run":
            return cmd_init_run(
                args.out,
                setup_id=args.setup_id,
                setup=args.setup,
                firmware_sha256=args.firmware_sha256,
            )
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
        return cmd_preflight(args.fw)
    if args.cmd == "probe":
        steps = [args.step] if args.step else ["inspect", "settings", "window"]
        return run_probe_steps(steps, dry_run=args.dry_run)
    if args.cmd == "backup":
        steps = [args.step] if args.step else ["program", "secondary"]
        return run_probe_steps(steps, dry_run=args.dry_run)
    if args.cmd == "resume":
        try:
            return run_probe_resume(args.capture_dir, dry_run=args.dry_run)
        except (ValueError, OSError) as exc:
            parser.error(str(exc))
    if args.cmd == "stage-sd":
        try:
            return cmd_stage_sd(
                args.sd_root,
                args.fw,
                dry_run=args.dry_run,
                with_recipes=args.with_recipes,
                expected_sha256=args.expected_sha256,
                kind=args.kind,
                manifest_path=args.manifest,
            )
        except (ValueError, KeyError, OSError, TypeError) as exc:
            parser.error(str(exc))
    if args.cmd == "verify-sd":
        try:
            return cmd_verify_sd(
                args.sd_root,
                expected_sha256=args.expected_sha256,
                kind=args.kind,
                manifest_path=args.manifest,
            )
        except (ValueError, KeyError, OSError, TypeError) as exc:
            parser.error(str(exc))
    if args.cmd == "inspect-window":
        return cmd_inspect_window(args.window_bin, args.base_addr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
