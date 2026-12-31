#!/usr/bin/env python3
"""GM-STORM1 Firmware Patcher & Panasonic v2 Container Packager (`GM1__V11.bin`).

Pipeline:
1. Build `gm1-firmware` (`--target armv7a-none-eabi --release --bin gm1-payload`) and extract
   stripped flat binary via `llvm-objcopy`.
2. Verify payload fits strictly within the verified `03_armcode.decoded.bin` code-cave bounds
   from `build/gm1_v11_symbols.json` and that target cave bytes are 0x00.
3. Reconstruct base GM1 v0.2.14 LUT components (`program` bank-preserving 0x880000 prefix,
   `guires`, `program2`) via `vendor/lumix-firmware-research/tools/lumix_lut_components.py`.
4. Inject `gm1-payload.bin` into `03_armcode.decoded.bin` at `0x002d2000`.
5. Encrypt all 4 components with `panasonic-aes5 --encrypt`, assemble a CRC32- & SHA-256-verified
   Panasonic v2 container at `build/dist/GM1__V11.bin`, and verify round-trip integrity.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
VENDOR = ROOT / "vendor" / "lumix-firmware-research"
OFFICIAL_FW = ROOT / "firmware" / "official-gm1-v11" / "GM1__V11.bin"
DECODED_DIR = ROOT / "build" / "gm1-v11-decoded"
SYMBOLS_JSON = ROOT / "build" / "gm1_v11_symbols.json"
AES5_BIN = ROOT / "build" / "panasonic-aes5"
ESHUTTER_WAV = ROOT / "assets" / "audio" / "codHitmarker.wav"
DEFAULT_OUT_DIR = ROOT / "build" / "dist"
LAST_BUILT_JSON = ROOT / "build" / "last_built.json"

OFFICIAL_SHA256 = "3e8b4aab23f79db160cd016af0e466011f047add07bb7441c642f6b70df30d90"
GM1_AES5_KEY = "350481b566d22d5b89dc46775e644622"
# Stock `program` is 0x900000 bytes, with `0x880000..0x900000` (512 KiB) 100% 0xFF (user LUT bank).
# Truncating at `0x880000` preserves any on-camera LUT bank state across firmware flashes.
BANK_PRESERVING_PREFIX = 0x880000
PAYLOAD_START = 0x1000
TABLE_OFFSET = 0x2EC
ENTRY_SIZE = 92
# Must be strictly above installed GM1 v1.1 (0x0110) so the PLAYBACK updater prompts;
# installed 00_program version words at 0x6a0/0x6a2 remain 0x0110 (matching gm1_lut_test_package.py).
ADVERTISED_VERSION = 0x0111


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def find_llvm_objcopy() -> Path:
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    vv = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line.split(":", 1)[1].strip() for line in vv.splitlines() if line.startswith("host:"))
    objcopy = Path(sysroot) / "lib" / "rustlib" / host / "bin" / "llvm-objcopy"
    if not objcopy.is_file():
        raise FileNotFoundError(f"llvm-objcopy not found at {objcopy}")
    return objcopy


def build_arm_payload(out_bin: Path) -> bytes:
    subprocess.run(
        [
            "cargo",
            "build",
            "-p",
            "gm1-firmware",
            "--target",
            "armv7a-none-eabi",
            "--release",
            "--bin",
            "gm1-payload",
        ],
        cwd=ROOT,
        check=True,
    )
    elf = ROOT / "target" / "armv7a-none-eabi" / "release" / "gm1-payload"
    out_bin.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run([str(find_llvm_objcopy()), "-O", "binary", str(elf), str(out_bin)], check=True)
    payload = out_bin.read_bytes()
    if len(payload) < 16 or struct.unpack_from("<I", payload, 0)[0] != 0x53545231:
        raise ValueError("gm1-payload.bin missing STR1 dispatch magic header")
    return payload


def inject_payload_into_armcode(
    armcode_plain: bytes,
    payload: bytes,
    symbols: dict,
) -> tuple[bytes, int, int]:
    caves = symbols["code_caves"]["armcode_03"]
    if not caves:
        raise ValueError("No code caves documented in gm1_v11_symbols.json for armcode_03")
    cave = caves[0]
    inject_offset = int(cave["aligned_start"], 16)
    max_bytes = int(cave["aligned_bytes"])
    if len(payload) > max_bytes:
        raise ValueError(
            f"Payload size {len(payload)} bytes exceeds code cave limit {max_bytes} bytes"
        )
    end = inject_offset + len(payload)
    if end > len(armcode_plain):
        raise ValueError("Injection range exceeds 03_armcode.decoded.bin length")
    if any(armcode_plain[inject_offset:end]):
        raise ValueError(
            f"Target code cave 0x{inject_offset:08x}..0x{end:08x} is not zero-filled!"
        )
    patched = bytearray(armcode_plain)
    patched[inject_offset:end] = payload
    return bytes(patched), inject_offset, max_bytes


# Verified stock 03_armcode.decoded.bin ARMv7-A boot-loader literal pool (0x020c..0x0264):
# copies NOR 0x41760000 + [0x2c0684..0x2d16b8) into RAM before zeroing .bss [0x340000..0x436d3c).
ARMCODE_BOOT_NOR_BASE_OFF = 0x00000244
ARMCODE_BOOT_DATA_END_OFF = 0x0000025C
ARMCODE_BOOT_BSS_START_OFF = 0x00000260
STOCK_ARMCODE_NOR_BASE = 0x41760000
STOCK_ARMCODE_DATA_END = 0x002D16B8
STOCK_ARMCODE_BSS_START = 0x00340000


def extend_arm_boot_copy_end(armcode: bytes, payload_end: int) -> tuple[bytes, dict]:
    """Extend the stock ARMv7-A boot-loader `.data` NOR->RAM copy end (`0x025c`) to cover CODE_CAVE.

    Without updating `0x025c`, the stock loader at `0x020c` stops copying at `0x002d16b8`,
    leaving `0x002d2000..0x00340000` uninitialized in ARM RAM.
    """
    if len(armcode) < ARMCODE_BOOT_BSS_START_OFF + 4:
        raise ValueError("03_armcode too short for boot-loader literal pool")
    nor_base = struct.unpack_from("<I", armcode, ARMCODE_BOOT_NOR_BASE_OFF)[0]
    data_end = struct.unpack_from("<I", armcode, ARMCODE_BOOT_DATA_END_OFF)[0]
    bss_start = struct.unpack_from("<I", armcode, ARMCODE_BOOT_BSS_START_OFF)[0]
    if nor_base != STOCK_ARMCODE_NOR_BASE or data_end != STOCK_ARMCODE_DATA_END or bss_start != STOCK_ARMCODE_BSS_START:
        raise ValueError(
            "Unexpected 03_armcode boot-loader literal pool: "
            f"nor=0x{nor_base:08x} data_end=0x{data_end:08x} bss_start=0x{bss_start:08x}"
        )
    aligned_end = (payload_end + 3) & ~3
    if not (0x002D2000 <= aligned_end <= STOCK_ARMCODE_BSS_START):
        raise ValueError(
            f"Boot copy end 0x{aligned_end:08x} outside [0x002d2000, 0x{STOCK_ARMCODE_BSS_START:08x}]"
        )
    patched = bytearray(armcode)
    struct.pack_into("<I", patched, ARMCODE_BOOT_DATA_END_OFF, aligned_end)
    return bytes(patched), {
        "offset": f"0x{ARMCODE_BOOT_DATA_END_OFF:08x}",
        "orig": f"0x{STOCK_ARMCODE_DATA_END:08x}",
        "patched": f"0x{aligned_end:08x}",
    }


def parse_official_directory(raw: bytes) -> dict[str, dict]:
    sys.path.insert(0, str(VENDOR / "tools"))
    from panasonic_upd import parse  # type: ignore

    entries = parse(raw, expected_model="GM1")
    return {e["name"]: e for e in entries}


def encrypt_component(plain: bytes, iv_hex: str, tmp_dir: Path, name: str) -> bytes:
    in_path = tmp_dir / f"{name}.plain.bin"
    out_path = tmp_dir / f"{name}.enc.bin"
    in_path.write_bytes(plain)
    if out_path.exists():
        out_path.unlink()
    subprocess.run(
        [
            str(AES5_BIN),
            "--encrypt",
            str(in_path),
            str(out_path),
            GM1_AES5_KEY,
            iv_hex,
            "0",
            str(len(plain)),
        ],
        check=True,
    )
    enc = out_path.read_bytes()
    if len(enc) != len(plain):
        raise ValueError(f"Encrypted length mismatch for {name}")
    return enc


def decrypt_component(
    container_path: Path,
    iv_hex: str,
    file_offset: int,
    size: int,
    out_path: Path,
) -> bytes:
    if out_path.exists():
        out_path.unlink()
    subprocess.run(
        [
            str(AES5_BIN),
            str(container_path),
            str(out_path),
            GM1_AES5_KEY,
            iv_hex,
            str(file_offset),
            str(size),
        ],
        check=True,
    )
    dec = out_path.read_bytes()
    if len(dec) != size:
        raise ValueError(f"Decrypted length mismatch: got {len(dec)}, expected {size}")
    return dec


def verify_container(
    container: bytes,
    expected_plains: dict[str, bytes],
    tmp_dir: Path,
    *,
    expected_destinations: dict[str, int] | None = None,
    allow_unsigned: bool = True,
) -> list[dict]:
    # 1. Verify outer IEEE CRC32 at offset 0x40 over body 0x200..
    stored_crc = struct.unpack_from("<I", container, 0x40)[0]
    calc_crc = zlib.crc32(container[0x200:]) & 0xFFFFFFFF
    if stored_crc != calc_crc:
        raise ValueError(f"Outer CRC32 mismatch: stored=0x{stored_crc:08x} calc=0x{calc_crc:08x}")

    # 2. Verify inner marker, directory uniqueness, non-overlap, and destinations
    sys.path.insert(0, str(VENDOR / "tools"))
    from panasonic_upd import parse  # type: ignore

    entries = parse(container, expected_model="GM1", allow_unsigned=allow_unsigned)
    if len(entries) != len(expected_plains):
        raise ValueError(f"Expected {len(expected_plains)} components, found {len(entries)}")

    seen_names: set[str] = set()
    file_spans: list[tuple[int, int, str]] = []
    dest_spans: list[tuple[int, int, str]] = []
    for entry in entries:
        name = entry["name"]
        if name in seen_names:
            raise ValueError(f"Duplicate directory entry for component {name!r}")
        seen_names.add(name)
        if name not in expected_plains:
            raise ValueError(f"Unexpected component {name!r} in container directory")

        plain = expected_plains[name]
        f_start = int(entry["file_offset"])
        f_size = int(entry["size"])
        f_end = f_start + f_size
        if f_start < PAYLOAD_START or f_end > len(container):
            raise ValueError(f"Component {name!r} file range 0x{f_start:x}..0x{f_end:x} out of bounds")
        file_spans.append((f_start, f_end, name))

        dest = int(entry["destination_offset_candidate"])
        if expected_destinations is not None:
            if name not in expected_destinations or dest != expected_destinations[name]:
                raise ValueError(
                    f"Unexpected destination for {name!r}: 0x{dest:x} != 0x{expected_destinations.get(name, -1):x}"
                )
        dest_spans.append((dest, dest + f_size, name))

        if f_size != len(plain) or entry["field32_hex"] != sha256_hex(plain):
            raise ValueError(f"Directory metadata/SHA-256 mismatch for {name}")

    # Reject overlapping file spans or overlapping flash destination spans.
    file_spans.sort()
    for (s0, e0, n0), (s1, e1, n1) in zip(file_spans, file_spans[1:]):
        if s1 < e0:
            raise ValueError(f"Overlapping file ranges between {n0!r} (..0x{e0:x}) and {n1!r} (0x{s1:x}..)")
    dest_spans.sort()
    for (s0, e0, n0), (s1, e1, n1) in zip(dest_spans, dest_spans[1:]):
        if s1 < e0:
            raise ValueError(f"Overlapping destination ranges between {n0!r} (..0x{e0:x}) and {n1!r} (0x{s1:x}..)")

    # 3. Independently decrypt EVERY emitted component and verify bit-exact plaintext & SHA-256.
    fw_tmp = tmp_dir / "verify_fw.bin"
    fw_tmp.write_bytes(container)
    for entry in entries:
        name = entry["name"]
        dec_tmp = tmp_dir / f"verify_{name}.dec.bin"
        dec = decrypt_component(
            fw_tmp,
            entry["field16_hex"],
            int(entry["file_offset"]),
            int(entry["size"]),
            dec_tmp,
        )
        if sha256_hex(dec) != entry["field32_hex"] or dec != expected_plains[name]:
            raise ValueError(
                f"Round-trip decryption failed for {name!r} (altered ciphertext or IV/key mismatch)!"
            )
    return entries


def _rel_path(path: Path) -> str:
    """Return a portable repo-relative POSIX path when `path` is inside `ROOT`."""
    try:
        return path.resolve().relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


def build_firmware(
    out_dir: Path,
    skip_cargo_build: bool = False,
    patch_hooks: bool = False,
    hook_names: list[str] | None = None,
    arm_only: bool = False,
    mn103_isp_lut_bridge: bool = False,
    mn103_slot: int | None = None,
    mn103_stage4a_sd_loader: bool = False,
    mn103_stage4b_osd_hook: bool = False,
    mn103_stage5_still_hook: bool = False,
    mn103_stage6_input_hook: bool = False,
    mn103_stage6_key_probe: bool = False,
    mn103_stage6_router_probe: bool = False,
    stage: str | None = None,
    eshutter_wav: Path | None = None,
) -> dict:
    if not OFFICIAL_FW.is_file():
        raise FileNotFoundError(f"Missing official firmware {OFFICIAL_FW}")
    official_raw = OFFICIAL_FW.read_bytes()
    if sha256_hex(official_raw) != OFFICIAL_SHA256:
        raise ValueError("Official GM1__V11.bin SHA-256 mismatch")
    if not AES5_BIN.is_file():
        raise FileNotFoundError(f"Missing {AES5_BIN}; compile tools/panasonic_aes5.c first")

    symbols = json.loads(SYMBOLS_JSON.read_text())
    payload_bin = ROOT / "build" / "gm1-payload.bin"
    payload = payload_bin.read_bytes() if (skip_cargo_build and payload_bin.is_file()) else build_arm_payload(payload_bin)

    # Reconstruct verified base GM1 v0.2.14 LUT components (program, guires, program2)
    with tempfile.TemporaryDirectory(prefix="gm1-storm1-fw-") as td:
        tmp = Path(td)
        if not arm_only:
            base_out = tmp / "base-luts"
            subprocess.run(
                [
                    sys.executable,
                    str(VENDOR / "tools" / "lumix_lut_components.py"),
                    "--recipe",
                    str(VENDOR / "recipes" / "gm1-v11-luts.json"),
                    "--program",
                    str(DECODED_DIR / "00_program.decoded.bin"),
                    "--guires",
                    str(DECODED_DIR / "01_guires.decoded.bin"),
                    "--program2",
                    str(DECODED_DIR / "02_program2.decoded.bin"),
                    "--out",
                    str(base_out),
                ],
                check=True,
            )

            # Preserve NOR saved LUT banks by truncating program at 0x880000
            program_full = (base_out / "program.bin").read_bytes()
            if any(b != 0xFF for b in program_full[BANK_PRESERVING_PREFIX:]):
                raise ValueError("program.bin tail above 0x880000 is not erased 0xFF")
            program_prefix = program_full[:BANK_PRESERVING_PREFIX]
            guires_plain = (base_out / "guires.bin").read_bytes()
            program2_plain = (base_out / "program2.bin").read_bytes()
            mn103_bridge_info: dict | None = None
            if mn103_isp_lut_bridge:
                sys.path.insert(0, str(Path(__file__).resolve().parent))
                import mn103_bridge  # type: ignore

                prog_mut = bytearray(program_prefix)
                p2_mut = bytearray(program2_plain)
                stub_off = mn103_bridge.MN103_BRIDGE_ADDR - 0x40000000
                env_end = stub_off + mn103_bridge.MN103_BRIDGE_ENVELOPE
                if prog_mut[stub_off:env_end] != b"\xff" * mn103_bridge.MN103_BRIDGE_ENVELOPE:
                    raise ValueError(
                        f"MN103 bridge envelope 0x{mn103_bridge.MN103_BRIDGE_ADDR:08x} is not erased 0xFF"
                    )
                if prog_mut[0x5C5B40] != 0x00:
                    raise ValueError("Unsigned update policy byte 0x5c5b40 is not 0x00")
                if mn103_slot == -1:
                    stub = mn103_bridge.encode_mn103_stage3b_photo_style_bridge(
                        diag_custom_checkpoint=mn103_stage4a_sd_loader
                    )
                else:
                    stub = mn103_bridge.encode_mn103_isp_lut_bridge(slot=mn103_slot)
                prog_mut[stub_off : stub_off + len(stub)] = stub

                hook_off = mn103_bridge.MN103_CONSTRUCTOR_TAIL_SITE - 0x7BC00000
                jmp5 = mn103_bridge.encode_mn103_jmp5(
                    mn103_bridge.MN103_CONSTRUCTOR_TAIL_SITE, mn103_bridge.MN103_BRIDGE_ADDR
                )
                prev_bytes = bytes(p2_mut[hook_off : hook_off + 5])
                p2_mut[hook_off : hook_off + 5] = jmp5
                mn103_bridge_info = {
                    "stub_addr": f"0x{mn103_bridge.MN103_BRIDGE_ADDR:08x}",
                    "stub_bytes": len(stub),
                    "hook_site": f"0x{mn103_bridge.MN103_CONSTRUCTOR_TAIL_SITE:08x}",
                    "prev_bytes": prev_bytes.hex(),
                    "patch_bytes": jmp5.hex(),
                }
                if mn103_stage4a_sd_loader:
                    loader_off = mn103_bridge.MN103_STAGE4A_LOADER_ADDR - 0x40000000
                    loader_end = loader_off + mn103_bridge.MN103_STAGE4A_LOADER_MAX
                    if len(stub) > (mn103_bridge.MN103_STAGE4A_LOADER_ADDR - mn103_bridge.MN103_BRIDGE_ADDR):
                        raise ValueError("Stage 3b stub overlaps Stage 4a loader at 0x40830400")
                    if prog_mut[loader_off:loader_end] != b"\xff" * mn103_bridge.MN103_STAGE4A_LOADER_MAX:
                        raise ValueError("MN103 Stage 4a loader envelope 0x40830400 is not erased 0xFF")
                    # Hook Task 9 Receive (`0x402458D0`: `call 0x7bc8733f, [d2,a2], 16`) so
                    # A:\STORM1.CFG (strict 8.3) loads once SD mount & ARM 0x8013 are both ready.
                    rx_off = mn103_bridge.MN103_TASK9_RECEIVE_SITE - 0x40000000
                    expected_rx = bytes.fromhex("dd6f1aa43ba010")
                    if bytes(prog_mut[rx_off : rx_off + 7]) != expected_rx:
                        raise ValueError(
                            f"Unexpected bytes at 0x402458d0: {bytes(prog_mut[rx_off : rx_off + 7]).hex()}"
                        )
                    loader_stub = mn103_bridge.encode_mn103_stage4a_sd_config_loader(
                        dump_osd_telemetry=False,
                    )
                    prog_mut[loader_off : loader_off + len(loader_stub)] = loader_stub
                    jmp7_rx = mn103_bridge.encode_mn103_jmp7_nop2(
                        mn103_bridge.MN103_TASK9_RECEIVE_SITE,
                        mn103_bridge.MN103_STAGE4A_LOADER_ADDR,
                    )
                    prog_mut[rx_off : rx_off + 7] = jmp7_rx
                    mn103_bridge_info["stage4a_sd_loader"] = {
                        "loader_addr": f"0x{mn103_bridge.MN103_STAGE4A_LOADER_ADDR:08x}",
                        "loader_bytes": len(loader_stub),
                        "ui_hook_site": f"0x{mn103_bridge.MN103_TASK9_RECEIVE_SITE:08x}",
                        "prev_bytes": expected_rx.hex(),
                        "patch_bytes": jmp7_rx.hex(),
                    }
                if mn103_stage4b_osd_hook:
                    osd_off = mn103_bridge.MN103_STAGE4B_OSD_ADDR - 0x40000000
                    osd_end = osd_off + mn103_bridge.MN103_STAGE4B_OSD_MAX
                    if prog_mut[osd_off:osd_end] != b"\xff" * mn103_bridge.MN103_STAGE4B_OSD_MAX:
                        raise ValueError("MN103 Stage 4b OSD envelope 0x40830800 is not erased 0xFF")
                    osd_stub = mn103_bridge.encode_mn103_stage4b_osd_hook()
                    prog_mut[osd_off : osd_off + len(osd_stub)] = osd_stub
                    c1_off = mn103_bridge.MN103_OSD_CALLER1_SITE - 0x7BC00000
                    c2_off = mn103_bridge.MN103_OSD_CALLER2_SITE - 0x7BC00000
                    expected_c1 = bytes.fromhex("ddcfb2fbfff098")
                    expected_c2 = bytes.fromhex("dd25aefbfff098")
                    if bytes(p2_mut[c1_off : c1_off + 7]) != expected_c1:
                        raise ValueError(
                            f"Unexpected bytes at 0x7bd263d8: {bytes(p2_mut[c1_off : c1_off + 7]).hex()}"
                        )
                    if bytes(p2_mut[c2_off : c2_off + 7]) != expected_c2:
                        raise ValueError(
                            f"Unexpected bytes at 0x7bd26882: {bytes(p2_mut[c2_off : c2_off + 7]).hex()}"
                        )
                    jmp7_c1 = mn103_bridge.encode_mn103_jmp7_nop2(
                        mn103_bridge.MN103_OSD_CALLER1_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR,
                    )
                    jmp7_c2 = mn103_bridge.encode_mn103_jmp7_nop2(
                        mn103_bridge.MN103_OSD_CALLER2_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_ENTRY2_OFF,
                    )
                    p2_mut[c1_off : c1_off + 7] = jmp7_c1
                    p2_mut[c2_off : c2_off + 7] = jmp7_c2
                    f1_off = mn103_bridge.MN103_OSD_FLIP1_SITE - 0x7BC00000
                    f2_off = mn103_bridge.MN103_OSD_FLIP2_SITE - 0x7BC00000
                    expected_f1 = bytes.fromhex("dd23abfbfff018")
                    expected_f2 = bytes.fromhex("dda1aafbfff018")
                    if bytes(p2_mut[f1_off : f1_off + 7]) != expected_f1:
                        raise ValueError(
                            f"Unexpected bytes at 0x7bd26e9f: {bytes(p2_mut[f1_off : f1_off + 7]).hex()}"
                        )
                    if bytes(p2_mut[f2_off : f2_off + 7]) != expected_f2:
                        raise ValueError(
                            f"Unexpected bytes at 0x7bd26f21: {bytes(p2_mut[f2_off : f2_off + 7]).hex()}"
                        )
                    p2_mut[f1_off : f1_off + 7] = mn103_bridge.encode_mn103_jmp7_nop2(
                        mn103_bridge.MN103_OSD_FLIP1_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP1_OFF,
                    )
                    p2_mut[f2_off : f2_off + 7] = mn103_bridge.encode_mn103_jmp7_nop2(
                        mn103_bridge.MN103_OSD_FLIP2_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP2_OFF,
                    )
                    d_off = mn103_bridge.MN103_OSD_DRAW_SITE - 0x7BC00000
                    s_off = mn103_bridge.MN103_OSD_SWAP_SITE - 0x7BC00000
                    if bytes(p2_mut[d_off : d_off + 5]) != bytes.fromhex("cdbe00f024"):
                        raise ValueError(f"Unexpected bytes at 0x7bd25f9a: {bytes(p2_mut[d_off : d_off + 5]).hex()}")
                    if bytes(p2_mut[s_off : s_off + 5]) != bytes.fromhex("cd640ef044"):
                        raise ValueError(f"Unexpected bytes at 0x7bd25fb3: {bytes(p2_mut[s_off : s_off + 5]).hex()}")
                    p2_mut[d_off : d_off + 5] = mn103_bridge.encode_mn103_jmp5(
                        mn103_bridge.MN103_OSD_DRAW_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_DRAW_OFF,
                    )
                    p2_mut[s_off : s_off + 5] = mn103_bridge.encode_mn103_jmp5(
                        mn103_bridge.MN103_OSD_SWAP_SITE,
                        mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_SWAP_OFF,
                    )
                    mn103_bridge_info["stage4b_osd_hook"] = {
                        "stub_addr": f"0x{mn103_bridge.MN103_STAGE4B_OSD_ADDR:08x}",
                        "stub_bytes": len(osd_stub),
                        "caller1_site": f"0x{mn103_bridge.MN103_OSD_CALLER1_SITE:08x}",
                        "caller2_site": f"0x{mn103_bridge.MN103_OSD_CALLER2_SITE:08x}",
                        "flip1_site": f"0x{mn103_bridge.MN103_OSD_FLIP1_SITE:08x}",
                        "flip2_site": f"0x{mn103_bridge.MN103_OSD_FLIP2_SITE:08x}",
                        "draw_site": f"0x{mn103_bridge.MN103_OSD_DRAW_SITE:08x}",
                        "swap_site": f"0x{mn103_bridge.MN103_OSD_SWAP_SITE:08x}",
                    }
                if mn103_stage5_still_hook:
                    s5_off = mn103_bridge.MN103_STAGE5_STILL_ADDR - 0x40000000
                    s5_end = s5_off + mn103_bridge.MN103_STAGE5_STILL_MAX
                    if prog_mut[s5_off:s5_end] != b"\xff" * mn103_bridge.MN103_STAGE5_STILL_MAX:
                        raise ValueError("MN103 Stage 5 still envelope 0x40830C00 is not erased 0xFF")
                    s5_stub = mn103_bridge.encode_mn103_stage5_still_hook()
                    prog_mut[s5_off : s5_off + len(s5_stub)] = s5_stub
                    s5_sites = [
                        (
                            mn103_bridge.MN103_STILL_JPEG_CALL_SITE,
                            bytes.fromhex("cdf503f018"),
                            mn103_bridge.MN103_STAGE5_STILL_ADDR,
                        ),
                        (
                            mn103_bridge.MN103_STILL_21090_CALL_SITE,
                            bytes.fromhex("cd2602f038"),
                            mn103_bridge.MN103_STAGE5_STILL_ADDR + mn103_bridge.MN103_STAGE5_ENTRY_B_OFF,
                        ),
                        (
                            mn103_bridge.MN103_STILL_1SLOT_CALL_SITE,
                            bytes.fromhex("cd9e04f014"),
                            mn103_bridge.MN103_STAGE5_STILL_ADDR + mn103_bridge.MN103_STAGE5_ENTRY_C_OFF,
                        ),
                    ]
                    for site_addr, expected_5, target_addr in s5_sites:
                        off_5 = site_addr - 0x7BC00000
                        if bytes(p2_mut[off_5 : off_5 + 5]) != expected_5:
                            raise ValueError(
                                f"Unexpected bytes at 0x{site_addr:08x}: {bytes(p2_mut[off_5 : off_5 + 5]).hex()}"
                            )
                        p2_mut[off_5 : off_5 + 5] = mn103_bridge.encode_mn103_jmp5(site_addr, target_addr)
                    mn103_bridge_info["stage5_still_hook"] = {
                        "stub_addr": f"0x{mn103_bridge.MN103_STAGE5_STILL_ADDR:08x}",
                        "stub_bytes": len(s5_stub),
                        "sites": [f"0x{s[0]:08x}" for s in s5_sites],
                    }
                if mn103_stage6_input_hook:
                    s6_off = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
                    s6_end = s6_off + mn103_bridge.MN103_STAGE6_INPUT_MAX
                    if prog_mut[s6_off:s6_end] != b"\xff" * mn103_bridge.MN103_STAGE6_INPUT_MAX:
                        raise ValueError("MN103 Stage 6 input envelope 0x40830D00 is not erased 0xFF")
                    if mn103_stage6_router_probe:
                        s6_stub = mn103_bridge.encode_mn103_router_probe()
                        prog_mut[s6_off : s6_off + len(s6_stub)] = s6_stub
                        r_off = mn103_bridge.MN103_KEY_DISPATCH_TARGET - 0x40000000
                        expected_5 = bytes.fromhex("9246048308")
                        if bytes(prog_mut[r_off : r_off + 5]) != expected_5:
                            raise ValueError(
                                f"Unexpected bytes at 0x400fa5cb: {bytes(prog_mut[r_off : r_off + 5]).hex()}"
                            )
                        prog_mut[r_off : r_off + 5] = mn103_bridge.encode_mn103_jmp5(
                            mn103_bridge.MN103_KEY_DISPATCH_TARGET,
                            mn103_bridge.MN103_STAGE6_INPUT_ADDR,
                        )
                        s6_sites_str = [f"0x{mn103_bridge.MN103_KEY_DISPATCH_TARGET:08x}"]
                    else:
                        s6_stub = mn103_bridge.encode_mn103_stage6_input_hook(
                            key_probe=mn103_stage6_key_probe
                        )
                        prog_mut[s6_off : s6_off + len(s6_stub)] = s6_stub
                        s6_sites = [
                            (
                                mn103_bridge.MN103_KEY_SITE1,
                                bytes.fromhex("ddc4befaffe014"),
                                mn103_bridge.MN103_STAGE6_INPUT_ADDR,
                            ),
                        ]
                        for site_addr, expected_7, target_addr in s6_sites:
                            off_7 = site_addr - 0x40000000
                            if bytes(prog_mut[off_7 : off_7 + 7]) != expected_7:
                                raise ValueError(
                                    f"Unexpected bytes at 0x{site_addr:08x}: {bytes(prog_mut[off_7 : off_7 + 7]).hex()}"
                                )
                            prog_mut[off_7 : off_7 + 7] = (
                                mn103_bridge.encode_mn103_jmp5(site_addr, target_addr) + b"\xcb\xcb"
                            )
                        s6_sites_str = [f"0x{s[0]:08x}" for s in s6_sites]
                        if not mn103_stage6_key_probe:
                            lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
                            expected_5 = bytes.fromhex("cd5e0bf02c")
                            if bytes(prog_mut[lv_off : lv_off + 5]) != expected_5:
                                raise ValueError(
                                    f"Unexpected bytes at 0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}: "
                                    f"{bytes(prog_mut[lv_off : lv_off + 5]).hex()}"
                                )
                            prog_mut[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
                                mn103_bridge.MN103_LIVE_KEYS_SITE,
                                mn103_bridge.MN103_STAGE6_INPUT_ADDR
                                + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
                            )
                            wav_path = Path(eshutter_wav) if eshutter_wav is not None else ESHUTTER_WAV
                            if not wav_path.is_file():
                                raise FileNotFoundError(f"Missing required e-shutter WAV: {wav_path}")
                            eshutter_info = mn103_bridge.patch_eshutter_sound(
                                prog_mut, str(wav_path)
                            )
                            eshutter_info["wav"] = _rel_path(wav_path)
                            mn103_bridge_info["stage6_eshutter_sound"] = eshutter_info
                            s6_sites_str.append(f"0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}")
                    mn103_bridge_info["stage6_input_hook"] = {
                        "stub_addr": f"0x{mn103_bridge.MN103_STAGE6_INPUT_ADDR:08x}",
                        "stub_bytes": len(s6_stub),
                        "sites": s6_sites_str,
                    }
                program_prefix = bytes(prog_mut)
                program2_plain = bytes(p2_mut)
        else:
            mn103_bridge_info = None

        # Inject GM-STORM1 ARMv7-A payload into 03_armcode.decoded.bin, apply any opt-in
        # hooks, and extend the stock boot loader's NOR->RAM copy limit (`0x025c`) to cover
        # both CODE_CAVE payload and any emitted bridge stubs.
        armcode_orig = (DECODED_DIR / "03_armcode.decoded.bin").read_bytes()
        armcode_patched, inject_offset, cave_max = inject_payload_into_armcode(
            armcode_orig, payload, symbols
        )
        applied_hooks: list[dict] = []
        if patch_hooks or hook_names is not None:
            sys.path.insert(0, str(Path(__file__).resolve().parent))
            import trampoline  # type: ignore

            armcode_patched, applied_hooks = trampoline.apply_hook_trampolines(
                armcode_patched, payload, hook_names=hook_names
            )
        boot_copy_target_end = max(
            [inject_offset + len(payload)]
            + [int(h["stub_end"]) for h in applied_hooks if "stub_end" in h]
        )
        armcode_patched, boot_copy_patch = extend_arm_boot_copy_end(
            armcode_patched, boot_copy_target_end
        )

        official_dir = parse_official_directory(official_raw)
        if arm_only:
            ordered_plains = {"armcode": armcode_patched}
        else:
            # Intentionally emit only the 4 executable/UI components and omit stock `other`
            # (3.67 MB `DYC0` sensor calibration tables) and `eep` (384 KiB `Pana` EEPROM)
            # so per-camera calibration and user EEPROM/NOR state are preserved on flash.
            ordered_plains = {
                "program": program_prefix,
                "guires": guires_plain,
                "program2": program2_plain,
                "armcode": armcode_patched,
            }

        raw = bytearray(official_raw[:PAYLOAD_START])
        raw[0x200] = 0  # Unsigned policy marker (\0anasonic\0\0\0)
        raw[0x220:0x260] = bytes(64)
        struct.pack_into("<HH", raw, 0x1C, ADVERTISED_VERSION, ADVERTISED_VERSION)
        struct.pack_into("<I", raw, 0x2E8, len(ordered_plains))
        raw[TABLE_OFFSET:PAYLOAD_START] = bytes(PAYLOAD_START - TABLE_OFFSET)

        for idx, (name, plain) in enumerate(ordered_plains.items()):
            entry = official_dir[name]
            enc = encrypt_component(plain, entry["field16_hex"], tmp, name)
            struct.pack_into(
                "<12s4I32s16s16s",
                raw,
                TABLE_OFFSET + idx * ENTRY_SIZE,
                name.encode("ascii"),
                len(raw) - 0x200,
                len(plain),
                entry["destination_offset_candidate"],
                3,
                bytes.fromhex(sha256_hex(plain)),
                bytes.fromhex(entry["field16_hex"]),
                bytes.fromhex(entry["reserved16_hex"]),
            )
            raw.extend(enc)

        struct.pack_into("<I", raw, 0x3C, len(raw) - 0x200)
        raw[0x2A0:0x2E0] = raw[:0x40]
        outer_crc = zlib.crc32(raw[0x200:]) & 0xFFFFFFFF
        struct.pack_into("<I", raw, 0x40, outer_crc)

        container = bytes(raw)
        expected_dests = {
            name: int(official_dir[name]["destination_offset_candidate"])
            for name in ordered_plains
        }
        verify_container(container, ordered_plains, tmp, expected_destinations=expected_dests)

    out_dir.mkdir(parents=True, exist_ok=True)
    fw_out = out_dir / "GM1__V11.bin"
    fw_out.write_bytes(container)

    manifest = {
        "model": "DMC-GM1",
        "stage": stage,
        "arm_only": arm_only,
        "output_file": _rel_path(fw_out),
        "output_bytes": len(container),
        "output_sha256": sha256_hex(container),
        "outer_crc32": f"0x{outer_crc:08x}",
        "arm_payload": {
            "bytes": len(payload),
            "inject_offset": f"0x{inject_offset:08x}",
            "code_cave_max_bytes": cave_max,
            "utilization_pct": round(100.0 * len(payload) / cave_max, 3),
            "sha256": sha256_hex(payload),
            "boot_copy_end_patch": boot_copy_patch,
        },
        "hooks": applied_hooks,
        "mn103_bridge": mn103_bridge_info,
        "components": {
            name: {"bytes": len(data), "sha256": sha256_hex(data)}
            for name, data in ordered_plains.items()
        },
        "omitted_components": sorted(set(official_dir) - set(ordered_plains)),
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    try:
        fw_out.resolve().relative_to(ROOT / "build")
    except ValueError:
        pass
    else:
        LAST_BUILT_JSON.write_text(
            json.dumps(
                {
                    "stage": stage,
                    "fw_path": _rel_path(fw_out),
                    "outer_crc32": manifest["outer_crc32"],
                    "output_sha256": manifest["output_sha256"],
                    "arm_payload_sha256": manifest["arm_payload"]["sha256"],
                },
                indent=2,
            )
            + "\n"
        )
    print(
        f"[build_fw] Built {fw_out} ({len(container):,} bytes, CRC32=0x{outer_crc:08x}, "
        f"payload={len(payload)}/{cave_max} B, hooks={len(applied_hooks)})"
    )
    return manifest


# Phase-C staged bring-up presets (strictly ordered from lowest to highest risk).
STAGE_PRESETS: dict[str, dict] = {
    "0a": {
        "arm_only": True,
        "hook_names": [],
        "description": "Stage 0a: ARM-only inert CODE_CAVE + [0x025c] copy (zero hooks, zero MN103 edits)",
    },
    "0b": {
        "arm_only": True,
        "hook_names": ["cold_boot_passthrough", "ipc_register_0x8013"],
        "description": "Stage 0b: ARM-only main() passthrough + Task 1 0x8013 registration (zero LUT_ARENA touch)",
    },
    "1": {
        "arm_only": True,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013"],
        "description": "Stage 1: ARM-only gm1_cold_start() in upper pool10 (0x33100000) + 0x8013 listener",
    },
    "2": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013"],
        "mn103_isp_lut_bridge": False,
        "description": "Stage 2: Full 4-component gm1-v11-luts (low pool10) + live GM-STORM1 ARM runtime (upper pool10)",
    },
    "3a": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": None,
        "description": "Stage 3a: Full 4-component + MN103 0x40830000 -> ARM 0x8013 live GM-STORM1 9x9x9 ISP LUT bridge",
    },
    "3b": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": -1,
        "mn103_stage4a_sd_loader": False,
        "description": "Stage 3b: Full 4-component + live 6-recipe Photo Style 1..6 switcher (0=Stock, 1=Kodak2383, 2=ClassicChrome, 3=AcrosMono, 4=Cinestill800T, 5=Portra400, 6=GameBoy1998)",
    },
    "4a": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013_poller"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": -1,
        "mn103_stage4a_sd_loader": True,
        "mn103_stage4b_osd_hook": False,
        "description": "Stage 4a: Stage 3b + Task 9 8.3 A:\\STORM1.CFG SD loader (0x402458d0 -> 0x40830400) + ARM Task 1 100 Hz mailbox poller",
    },
    "4b": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013_poller"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": -1,
        "mn103_stage4a_sd_loader": True,
        "mn103_stage4b_osd_hook": True,
        "mn103_stage5_still_hook": False,
        "description": "Stage 4b: Stage 4a + live GM-STORM1 HUD top banner via AVIO_PLANE_SetGfxDisplaySource (0x7bd263d8/0x7bd26882 -> 0x40830800)",
    },
    "5": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013_poller"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": -1,
        "mn103_stage4a_sd_loader": True,
        "mn103_stage4b_osd_hook": True,
        "mn103_stage5_still_hook": True,
        "mn103_stage6_input_hook": False,
        "description": "Stage 5: Stage 4a + 4b live HUD telemetry + 3-path Task 27 pre-JPEG still grading (0x7bd2eaeb/e9ef/ebb7 -> 0x40830c00)",
    },
    "6": {
        "arm_only": False,
        "hook_names": ["cold_boot_init", "ipc_register_0x8013_poller"],
        "mn103_isp_lut_bridge": True,
        "mn103_slot": -1,
        "mn103_stage4a_sd_loader": True,
        "mn103_stage4b_osd_hook": True,
        "mn103_stage5_still_hook": True,
        "mn103_stage6_input_hook": True,
        "description": "Stage 6: Full interactive GM-STORM1 shell + Stage 5 NV16 full-res still FX/GlitchRack + SD config save + live 60fps hardware ISP LUT",
    },
}

LATEST_STAGE = "6"


def resolve_stage(stage: str | None) -> str | None:
    """Resolve user-facing `--stage` aliases (e.g. `latest` -> `LATEST_STAGE`)."""
    return LATEST_STAGE if stage == "latest" else stage


def main() -> int:
    parser = argparse.ArgumentParser(description="Build GM-STORM1 GM1__V11.bin firmware package")
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_OUT_DIR)
    parser.add_argument("--skip-cargo-build", action="store_true")
    parser.add_argument(
        "--stage",
        choices=tuple(STAGE_PRESETS.keys()) + ("latest",),
        default=None,
        help=f"Staged bring-up preset (or 'latest' -> {LATEST_STAGE}); overrides --arm-only/--hooks",
    )
    parser.add_argument(
        "--patch-hooks",
        action="store_true",
        help="Opt-in: patch verified Thumb-2 -> ARMv7-A hook trampolines into 03_armcode",
    )
    parser.add_argument(
        "--hooks",
        type=str,
        default=None,
        help="Opt-in comma-separated hook names (e.g. cold_boot_passthrough or cold_boot_init)",
    )
    parser.add_argument(
        "--arm-only",
        action="store_true",
        help="Stage-0 safe package: emit only 03_armcode, leaving MN103 program/guires/program2 untouched on flash",
    )
    parser.add_argument(
        "--slot",
        type=int,
        default=None,
        help="Optional GM-STORM1 recipe slot (0..14) to select in Stage 3a MN103 bridge (e.g. 3=AcrosMono)",
    )
    parser.add_argument(
        "--key-probe",
        action="store_true",
        help="Stage 6 diagnostic: 100%% pass-through live key-code HUD overlay (zero swallowing, zero freezing)",
    )
    parser.add_argument(
        "--router-probe",
        action="store_true",
        help="Stage 6 diagnostic: 100%% pass-through central 0x400fa5cb UI router probe (logs all 0x0F0000xx events)",
    )
    parser.add_argument(
        "--eshutter-wav",
        type=Path,
        default=None,
        help="Optional override WAV path for the Stage 6 custom electronic shutter sound (defaults to assets/audio/codHitmarker.wav)",
    )
    args = parser.parse_args()
    args.stage = resolve_stage(args.stage)
    if args.stage is not None:
        preset = STAGE_PRESETS[args.stage]
        selected_hooks = list(preset["hook_names"]) if preset["hook_names"] else None
        arm_only = bool(preset["arm_only"])
        mn103_isp_lut_bridge = bool(preset.get("mn103_isp_lut_bridge", False))
        mn103_slot = args.slot if args.slot is not None else preset.get("mn103_slot")
        mn103_stage4a_sd_loader = bool(preset.get("mn103_stage4a_sd_loader", False))
        mn103_stage4b_osd_hook = bool(preset.get("mn103_stage4b_osd_hook", False))
        mn103_stage5_still_hook = bool(preset.get("mn103_stage5_still_hook", False))
        mn103_stage6_input_hook = bool(preset.get("mn103_stage6_input_hook", False))
        patch_hooks = False
    else:
        selected_hooks = [h.strip() for h in args.hooks.split(",") if h.strip()] if args.hooks else None
        arm_only = args.arm_only
        mn103_isp_lut_bridge = False
        mn103_slot = args.slot
        mn103_stage4a_sd_loader = False
        mn103_stage4b_osd_hook = False
        mn103_stage5_still_hook = False
        mn103_stage6_input_hook = False
        patch_hooks = args.patch_hooks
    build_firmware(
        args.out_dir,
        skip_cargo_build=args.skip_cargo_build,
        patch_hooks=patch_hooks,
        hook_names=selected_hooks,
        arm_only=arm_only,
        mn103_isp_lut_bridge=mn103_isp_lut_bridge,
        mn103_slot=mn103_slot,
        mn103_stage4a_sd_loader=mn103_stage4a_sd_loader,
        mn103_stage4b_osd_hook=mn103_stage4b_osd_hook,
        mn103_stage5_still_hook=mn103_stage5_still_hook,
        mn103_stage6_input_hook=mn103_stage6_input_hook,
        mn103_stage6_key_probe=args.key_probe,
        mn103_stage6_router_probe=args.router_probe,
        stage=args.stage,
        eshutter_wav=args.eshutter_wav,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
