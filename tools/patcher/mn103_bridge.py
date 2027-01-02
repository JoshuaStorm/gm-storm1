#!/usr/bin/env python3
"""Thin Python bridge to the Rust `gm1-mn103` AM33-2 emitter + WAV PCM audio patcher.

All MN103 AM33-2 machine code and shared SDRAM addresses (`0xB31F_*`) are owned by Rust
(`crates/gm1-hal/src/ipc_layout.rs` + `crates/gm1-mn103/`). This module caches the single
JSON manifest emitted by `cargo run -q -p gm1-mn103` and exposes the constants/helpers
used by `build_fw.py`, `gm1_cosim.py`, and the Python E2E test suite.
"""

from __future__ import annotations

import functools
import json
import struct
import subprocess
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def gm1_mn103_bin() -> Path:
    """Ensure `target/debug/gm1-mn103` is up to date with `gm1-mn103` + `gm1-hal` Rust sources."""
    bin_path = ROOT / "target" / "debug" / "gm1-mn103"
    srcs = list((ROOT / "crates" / "gm1-mn103" / "src").glob("*.rs")) + list(
        (ROOT / "crates" / "gm1-hal" / "src").glob("*.rs")
    )
    need_build = (not bin_path.is_file()) or any(
        p.stat().st_mtime > bin_path.stat().st_mtime for p in srcs
    )
    if need_build:
        subprocess.run(["cargo", "build", "-q", "-p", "gm1-mn103"], cwd=ROOT, check=True)
    return bin_path


@functools.lru_cache(maxsize=1)
def _rust_manifest() -> dict:
    """Invoke `gm1-mn103` once per process and return its SDRAM map + hex hook blobs."""
    out = subprocess.check_output([str(gm1_mn103_bin())], text=True)
    return json.loads(out)


def patch_mn103_binaries(
    program_bytes: bytes,
    program2_bytes: bytes,
    *,
    isp_lut_bridge: bool = True,
    stage4a_sd_loader: bool = False,
    stage4b_osd_hook: bool = False,
    stage5_still_hook: bool = False,
    stage6_input_hook: bool = False,
    stage6_key_probe: bool = False,
    eshutter_wav: Path | None = None,
    eshutter_label: str | None = None,
    require_unsigned_policy: bool = False,
) -> tuple[bytes, bytes, dict | None]:
    """Delegate MN103 `00_program` + `02_program2` binary patching to Rust `gm1-mn103 patch-mn103`."""
    import tempfile

    with tempfile.TemporaryDirectory(prefix="gm1-mn103-patch-") as td:
        tmp = Path(td)
        p1_in = tmp / "p1_in.bin"
        p2_in = tmp / "p2_in.bin"
        p1_out = tmp / "p1_out.bin"
        p2_out = tmp / "p2_out.bin"
        p1_in.write_bytes(program_bytes)
        p2_in.write_bytes(program2_bytes)
        cmd = [
            str(gm1_mn103_bin()),
            "patch-mn103",
            "--program",
            str(p1_in),
            "--program2",
            str(p2_in),
            "--out-program",
            str(p1_out),
            "--out-program2",
            str(p2_out),
        ]
        if isp_lut_bridge:
            cmd.append("--isp-bridge")
        if stage4a_sd_loader:
            cmd.append("--sd-loader")
        if stage4b_osd_hook:
            cmd.append("--osd-hook")
        if stage5_still_hook:
            cmd.append("--still-hook")
        if stage6_input_hook:
            cmd.append("--input-hook")
        if stage6_key_probe:
            cmd.append("--key-probe")
        if require_unsigned_policy:
            cmd.append("--require-unsigned-policy")
        if eshutter_wav is not None:
            cmd.extend(["--eshutter-wav", str(eshutter_wav)])
            if eshutter_label is not None:
                cmd.extend(["--eshutter-label", eshutter_label])
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            raise ValueError(proc.stderr.strip() or "gm1-mn103 patch-mn103 failed")
        summary = json.loads(proc.stdout)
        return p1_out.read_bytes(), p2_out.read_bytes(), summary


def patch_armcode_binary(
    armcode_bytes: bytes,
    payload_bytes: bytes,
    *,
    inject_offset: int,
    cave_max_bytes: int,
    hook_names: list[str],
) -> tuple[bytes, dict]:
    """Delegate ARMv7-A `03_armcode` payload + trampoline patching to Rust `gm1-mn103 patch-arm`."""
    import tempfile

    with tempfile.TemporaryDirectory(prefix="gm1-arm-patch-") as td:
        tmp = Path(td)
        arm_in = tmp / "arm_in.bin"
        pay_in = tmp / "payload.bin"
        arm_out = tmp / "arm_out.bin"
        arm_in.write_bytes(armcode_bytes)
        pay_in.write_bytes(payload_bytes)
        cmd = [
            str(gm1_mn103_bin()),
            "patch-arm",
            "--armcode",
            str(arm_in),
            "--payload",
            str(pay_in),
            "--out-armcode",
            str(arm_out),
            "--inject-offset",
            hex(inject_offset),
            "--cave-max",
            str(cave_max_bytes),
        ]
        if hook_names:
            cmd.extend(["--hooks", ",".join(hook_names)])
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            raise ValueError(proc.stderr.strip() or "gm1-mn103 patch-arm failed")
        return arm_out.read_bytes(), json.loads(proc.stdout)


_MANIFEST = _rust_manifest()
_SDRAM = _MANIFEST["sdram"]

# Shared SDRAM addresses (single source of truth: `crates/gm1-hal/src/ipc_layout.rs`)
MN103_STAGE3B_BANK_BASE = int(_SDRAM["isp_lut_bank"])
MN103_STAGE3B_BANK_STRIDE = int(_SDRAM["isp_lut_stride"])
MN103_STAGE4A_CFG_BUF = int(_SDRAM["cfg_staging"])
MN103_IPC_PKT_BUF = int(_SDRAM["ipc_pkt"])
MN103_STAGE4B_OSD_DESC = int(_SDRAM["osd_desc"])
MN103_STAGE6_INPUT_MBOX = int(_SDRAM["input_mbox"])
MN103_STAGE6_HUD_FOCUS_ADDR = int(_SDRAM["hud_focus"])
MN103_STAGE6_WE_HID_LAYER1_ADDR = int(_SDRAM["we_hid_layer1"])
MN103_STAGE5_STILL_DESC = int(_SDRAM["still_desc"])
MN103_MBOX_REPLY = int(_SDRAM["ipc_mailbox"])
MN103_STAGE3B_ACTIVE_BANK = int(_SDRAM["active_bank"])
MN103_SDRAM_CMD_MBOX = int(_SDRAM["sdram_cmd_mbox"])
MN103_STILL_WAIT_OUTER = int(_SDRAM["still_wait_outer"])
MN103_STILL_WAIT_BACKOFF = int(_SDRAM["still_wait_backoff"])

# Magic tokens & verified DMC-GM1 v1.1 MN103 ROM/RAM hook addresses
IPC_MAGIC_STR1 = 0x53545231
STAGE4B_OSD_MAGIC = 0x4F534431
STAGE5_STILL_MAGIC = 0x59433531
MN103_STAGE6_SAVE_REQ_MAGIC = 0x31355653

MN103_BRIDGE_ADDR = 0x40830000
MN103_BRIDGE_ENVELOPE = 0x1000
MN103_CONSTRUCTOR_TAIL_SITE = 0x7BD9BEAB
MN103_CONSTRUCTOR_TAIL_RETURN = 0x7BD9BEB2
MN103_NATIVE_CONSTRUCTOR_TAIL = 0x7BDA5482
MN103_NATIVE_BANKED_COPY = 0x7BD9A58A
MN103_IPC_SEND = 0x7BC15CD5
IPC_CLASS2_MASK_ADDR = 0x93F0100C
IPC_SERVICE_0X8013_BIT = 1 << 19

MN103_STAGE4A_LOADER_ADDR = 0x40830400
MN103_STAGE4A_LOADER_MAX = 0x0400
MN103_TASK9_RECEIVE_SITE = 0x402458D0
MN103_TASK9_RECEIVE_RETURN = 0x402458D7
MN103_NATIVE_TASK9_RECEIVE = 0x7BC8733F
MN103_NATIVE_FILE_OPEN = 0x40246E3A
MN103_NATIVE_FILE_CLOSE = 0x40246EAC
MN103_NATIVE_FILE_READ = 0x40246EC8
MN103_NATIVE_FILE_SIZE = 0x40246F28

MN103_STAGE4B_OSD_ADDR = 0x40830800
MN103_STAGE4B_OSD_ENTRY2_OFF = 0x40
MN103_STAGE4B_OSD_FLIP1_OFF = 0xB0
MN103_STAGE4B_OSD_FLIP2_OFF = 0xF0
MN103_STAGE4B_OSD_DRAW_OFF = 0x180
MN103_STAGE4B_OSD_SWAP_OFF = 0x1C0
MN103_STAGE4B_OSD_CLUT_HIDE_OFF = 0x360
MN103_STAGE4B_OSD_MAX = 0x0400
MN103_AVIO_SET_GFX_SOURCE = 0x7BCE16A7
MN103_OSD_CALLER1_SITE = 0x7BD263D8
MN103_OSD_CALLER1_RETURN = 0x7BD263DF
MN103_OSD_CALLER2_SITE = 0x7BD26882
MN103_OSD_CALLER2_RETURN = 0x7BD26889
MN103_AVIO_CHANGE_GFX_ADDR = 0x7BCE19C2
MN103_OSD_FLIP1_SITE = 0x7BD26E9F
MN103_OSD_FLIP1_RETURN = 0x7BD26EA6
MN103_OSD_FLIP2_SITE = 0x7BD26F21
MN103_OSD_FLIP2_RETURN = 0x7BD26F28
MN103_OSD_DRAW_TARGET = 0x7BD26058
MN103_OSD_DRAW_SITE = 0x7BD25F9A
MN103_OSD_DRAW_RETURN = 0x7BD25F9F
MN103_OSD_SWAP_TARGET = 0x7BD26E17
MN103_OSD_SWAP_SITE = 0x7BD25FB3
MN103_OSD_SWAP_RETURN = 0x7BD25FB8
MN103_OSD_SWAP_SKIP_RETURN = 0x7BD2600E
MN103_OSD_SET_CLUT_HIDE_TARGET = 0x7BD250DC
MN103_OSD_CLUT_HIDE_SITE = 0x7BD5C17C
MN103_OSD_CLUT_HIDE_RETURN = 0x7BD5C183
MN103_OSD_PLAYBACK_FLAG = 0x7092EBD4
MN103_OSD_LAYER0_HIDE_FLAG = 0x7092EC0C
MN103_OSD_LAYER1_HIDE_FLAG = 0x7092EC10
MN103_STOCK_MENU_HIDE_BYTE = 0x70930224

MN103_STAGE5_STILL_ADDR = 0x40830C00
MN103_STAGE5_ENTRY_B_OFF = 0x30
MN103_STAGE5_ENTRY_C_OFF = 0x60
MN103_STAGE5_STILL_MAX = 0x0100
MN103_TASK27_SEND_MSG = 0x7BD30807
MN103_MEMPROT_LOCK = 0x4028C5C2
MN103_MEMPROT_UNLOCK = 0x4028C5D0
MN103_STILL_JPEG40_CALL_SITE = 0x7BD2E505
MN103_STILL_JPEG40_CALL_RETURN = 0x7BD2E50A
MN103_STILL_JPEG_CALL_SITE = 0x7BD2EAEB
MN103_STILL_21090_CALL_SITE = 0x7BD2E9EF
MN103_STILL_1SLOT_CALL_SITE = 0x7BD2EBB7

MN103_STAGE6_INPUT_ADDR = 0x40830D00
MN103_STAGE6_LIVE_KEYS_OFF = 0x80
MN103_STAGE6_INPUT_MAX = 0x0400
MN103_KEY_DISPATCH_TARGET = 0x400FA5CB
MN103_KEY_SITE1 = 0x4014E707
MN103_KEY_SITE1_RETURN = 0x4014E70E
MN103_LIVE_KEYS_SITE = 0x40212957
MN103_LIVE_KEYS_RETURN = 0x4021295C
MN103_LIVE_KEYS_TARGET = 0x402134B5
MN103_MENU_KEYS_TARGET = 0x4021566C
MN103_HW_DIAL_DISPATCH = 0x4022FF95
MN103_HW_ISO_NEXT = 0x4014D972
MN103_HW_ISO_PREV = 0x4014D9B4
MN103_HW_ISO_COMMIT = 0x4020E36E
MN103_HW_ISO_TABLE = 0x708F3A68
MN103_HW_AE_FLUSH = 0x4020AC23
MN103_HW_AE_RECALC = 0x4020DBC5
MN103_HW_UI_NOTIFY = 0x402262DC
MN103_LUMIX_KEY_PLAY = 0x08


def encode_mn103_jmp5(site_addr: int, target_addr: int) -> bytes:
    """Encode a 5-byte AM33 `jmp rel32` (`0xDC <i32 rel>`)."""
    return b"\xdc" + struct.pack("<I", (target_addr - site_addr) & 0xFFFFFFFF)


def encode_mn103_jmp7_nop2(site_addr: int, target_addr: int) -> bytes:
    """Encode a 7-byte AM33 `jmp rel32; nop; nop` replacing a 7-byte `call rel32`."""
    return encode_mn103_jmp5(site_addr, target_addr) + b"\xcb\xcb"


def encode_mn103_stage3b_photo_style_bridge(
    base_addr: int = MN103_BRIDGE_ADDR,
) -> bytes:
    assert base_addr == MN103_BRIDGE_ADDR
    return bytes.fromhex(_rust_manifest()["blobs"]["isp_lut_bridge"])


def encode_mn103_stage4a_sd_config_loader(
    base_addr: int = MN103_STAGE4A_LOADER_ADDR,
) -> bytes:
    assert base_addr == MN103_STAGE4A_LOADER_ADDR
    return bytes.fromhex(_rust_manifest()["blobs"]["sd_config_loader"])


def encode_mn103_stage4b_osd_hook(
    base_addr: int = MN103_STAGE4B_OSD_ADDR,
) -> bytes:
    assert base_addr == MN103_STAGE4B_OSD_ADDR
    return bytes.fromhex(_rust_manifest()["blobs"]["osd_hook"])


def encode_mn103_stage5_still_hook(
    base_addr: int = MN103_STAGE5_STILL_ADDR,
) -> bytes:
    assert base_addr == MN103_STAGE5_STILL_ADDR
    return bytes.fromhex(_rust_manifest()["blobs"]["still_hook"])


def encode_mn103_stage6_input_hook(
    base_addr: int = MN103_STAGE6_INPUT_ADDR,
    key_probe: bool = False,
) -> bytes:
    assert base_addr == MN103_STAGE6_INPUT_ADDR
    key = "input_hook_keyprobe" if key_probe else "input_hook"
    return bytes.fromhex(_rust_manifest()["blobs"][key])


# Electronic Shutter custom sound replacement (32 kHz 16-bit signed LE MONO PCM)
MN103_AUDIO_BANK_ROM_BASE = 0x5F2E1C
MN103_AUDIO_BANK_RAM_BASE = 0x70930AF0
MN103_ESHUTTER_PCM_RAM_ADDR = 0x709386D0
MN103_ESHUTTER_PCM_ROM_OFF = MN103_AUDIO_BANK_ROM_BASE + (
    MN103_ESHUTTER_PCM_RAM_ADDR - MN103_AUDIO_BANK_RAM_BASE
)
MN103_ESHUTTER_PCM_MAX_BYTES = 28672
MN103_ESHUTTER_DMA_MAX_BYTES = 6656
MN103_ESHUTTER_SAMPLE_RATE = 32000
MN103_ESHUTTER_CHANNELS = 1
MN103_ESHUTTER_PREROLL_FRAMES = 0

MN103_ESHUTTER_TABLE_PATCHES: tuple[tuple[int, int, int, int, int], ...] = (
    (20, 0x40355383, 3840, 0x4035538B, 0x709386D0),
    (21, 0x4035539B, 3838, 0x403553A3, 0x709395D0),
    (22, 0x403553B4, 6700, 0x403553BC, 0x7093A4CE),
    (14, 0x403553CD, 1280, 0x403553D5, 0x7093BEFA),
    (15, 0x403553E6, 1522, 0x403553EE, 0x7093C3FA),
    (16, 0x403553FF, 2880, 0x40355407, 0x7093C9EC),
    (17, 0x40355418, 2358, 0x40355420, 0x7093D52C),
    (18, 0x40355431, 2342, 0x40355439, 0x7093DE62),
    (19, 0x4035544A, 3912, 0x40355452, 0x7093E788),
)


def resample_wav_to_gm1_pcm(
    wav_path: str | bytes,
    target_rate: int = MN103_ESHUTTER_SAMPLE_RATE,
    max_bytes: int = MN103_ESHUTTER_DMA_MAX_BYTES,
    preroll_frames: int = MN103_ESHUTTER_PREROLL_FRAMES,
) -> bytes:
    """Load a 16-bit PCM WAV, downmix to mono, normalize to 0 dBFS, and resample to 64 B-aligned PCM."""
    with wave.open(str(wav_path), "rb") as wf:
        ch, sw, sr, nf = wf.getnchannels(), wf.getsampwidth(), wf.getframerate(), wf.getnframes()
        if sw != 2:
            raise ValueError(f"Expected 16-bit PCM WAV, got {sw * 8}-bit")
        raw = wf.readframes(nf)

    interleaved = struct.unpack(f"<{nf * ch}h", raw)
    mono = (
        list(interleaved)
        if ch == 1
        else [sum(interleaved[i * ch : (i + 1) * ch]) // ch for i in range(nf)]
    )
    first_nz = next((i for i, x in enumerate(mono) if abs(x) > 500), 0)
    mono = mono[max(0, first_nz - 16) :]
    if not mono:
        raise ValueError("WAV file contains no audio samples")

    peak = max(abs(x) for x in mono)
    gain = (32767.0 / peak) if peak > 0 else 1.0
    frame_bytes = MN103_ESHUTTER_CHANNELS * 2
    align_frames = 64 // frame_bytes
    ratio = sr / float(target_rate)
    max_frames = min(max_bytes, MN103_ESHUTTER_PCM_MAX_BYTES) // frame_bytes
    preroll = min(max(0, preroll_frames), max(0, max_frames - align_frames))
    active_frames = min(int(len(mono) / ratio), max_frames - preroll)
    total_frames = max(align_frames, ((preroll + active_frames) // align_frames) * align_frames)
    active_frames = max(0, total_frames - preroll)

    out = bytearray(total_frames * frame_bytes)
    last_idx = len(mono) - 1
    for i in range(active_frames):
        pos = i * ratio
        idx = int(pos)
        frac = pos - idx
        sample = mono[last_idx] if idx >= last_idx else (mono[idx] * (1.0 - frac) + mono[idx + 1] * frac)
        s = max(-32768, min(32767, int(round(sample * gain))))
        struct.pack_into("<h", out, (preroll + i) * 2, s)
    return bytes(out)


def patch_eshutter_sound(prog_mut: bytearray, wav_path: str) -> dict[str, object]:
    """Replace all 9 stock electronic shutter sound entries (`sound_id = 14..22`) in `00_program`."""
    pcm = resample_wav_to_gm1_pcm(wav_path)
    pcm_len = len(pcm)
    if pcm_len > 32767 or pcm_len > MN103_ESHUTTER_PCM_MAX_BYTES:
        raise ValueError(f"Resampled e-shutter PCM too large: {pcm_len} bytes")

    rom_off = MN103_ESHUTTER_PCM_ROM_OFF
    prog_mut[rom_off : rom_off + pcm_len] = pcm
    for snd_id, len_vma, stock_len, ptr_vma, stock_ptr in MN103_ESHUTTER_TABLE_PATCHES:
        len_off, ptr_off = len_vma - 0x40000000, ptr_vma - 0x40000000
        if bytes(prog_mut[len_off : len_off + 3]) != b"\x2d" + struct.pack("<H", stock_len):
            raise ValueError(f"Unexpected e-shutter len opcode for sound_id={snd_id} at 0x{len_vma:08x}")
        if bytes(prog_mut[ptr_off : ptr_off + 6]) != b"\xfc\xcd" + struct.pack("<I", stock_ptr):
            raise ValueError(f"Unexpected e-shutter ptr opcode for sound_id={snd_id} at 0x{ptr_vma:08x}")
        prog_mut[len_off : len_off + 3] = b"\x2d" + struct.pack("<H", pcm_len)
        prog_mut[ptr_off : ptr_off + 6] = b"\xfc\xcd" + struct.pack("<I", MN103_ESHUTTER_PCM_RAM_ADDR)

    return {
        "wav": str(wav_path),
        "ram_addr": f"0x{MN103_ESHUTTER_PCM_RAM_ADDR:08x}",
        "rom_off": f"0x{rom_off:06x}",
        "pcm_bytes": pcm_len,
        "duration_ms": round(pcm_len / (MN103_ESHUTTER_SAMPLE_RATE * MN103_ESHUTTER_CHANNELS * 2) * 1000.0, 1),
        "sound_ids": [e[0] for e in MN103_ESHUTTER_TABLE_PATCHES],
    }
