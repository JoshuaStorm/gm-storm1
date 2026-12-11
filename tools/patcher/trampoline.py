"""Thumb-2 <-> ARMv7-A interworking trampoline encoder & verifier for GM1 `03_armcode.decoded.bin`."""
from __future__ import annotations

import struct


def encode_thumb2_abs_jump_to_arm(patch_addr: int, target_arm_addr: int) -> bytes:
    """Encodes a Thumb-2 -> ARMv7-A absolute interworking jump (`LDR.W PC, [PC, #0]`).

    - 4-byte aligned `patch_addr`: emits 8 bytes (`LDR.W PC, [PC, #0]` + 32-bit ARM target).
    - 2-byte aligned `patch_addr`: prepends a 2-byte `NOP` (`0xBF00`) so the literal pool
      is 4-byte aligned (10 bytes total).
    - `target_arm_addr` must be 4-byte aligned (bit 0 = 0 selects ARM mode).
    """
    if (patch_addr & 1) != 0:
        raise ValueError(f"Thumb-2 jump patch_addr 0x{patch_addr:08x} must be 2-byte aligned")
    if (target_arm_addr & 3) != 0:
        raise ValueError(f"ARM target 0x{target_arm_addr:08x} must be 4-byte aligned")
    # Thumb-2 LDR.W PC, [PC, #0]: halfwords 0xF8DF, 0xF000
    body = struct.pack("<HHI", 0xF8DF, 0xF000, target_arm_addr)
    if (patch_addr & 3) == 2:
        return struct.pack("<H", 0xBF00) + body
    return body


def encode_arm_abs_jump(target_addr: int) -> bytes:
    """Encodes an 8-byte ARM -> ARM/Thumb absolute interworking jump (`LDR PC, [PC, #-4]`)."""
    # ARM LDR PC, [PC, #-4] = 0xE51FF004
    return struct.pack("<II", 0xE51FF004, target_addr)


# Confirmed stock `03_armcode.decoded.bin` (GM1 v1.1) Thumb-2 hook sites with prologue fingerprints.
# `dispatch_word_idx` indexes into `GM1_DISPATCH` (`DispatchTable`, 4-byte little-endian words).
HOOK_TABLE: dict[str, dict] = {
    "touch_hitbox": {
        "patch_addr": 0x0001371C,
        "expected_orig_hex": "8438b0f5bd7f07d2",
        "dispatch_word_idx": 10,  # hook_touch_hitbox
        "description": "Stock FUN_0001371c Thumb-2 touch hitbox -> gm1_hook_touch_hitbox",
    },
    "pre_jpeg_yuv": {
        "patch_addr": 0x00026B1A,
        "expected_orig_hex": "2de9f04100255e4a0126",
        "dispatch_word_idx": 11,  # hook_pre_jpeg_yuv
        "description": "Stock FUN_00026b1a Thumb-2 pre-JPEG YUV -> gm1_hook_pre_jpeg_yuv",
    },
}


def apply_hook_trampolines(
    armcode: bytes,
    payload: bytes,
    hook_names: list[str] | None = None,
) -> tuple[bytes, list[dict]]:
    """Patches verified Thumb-2 -> ARMv7-A trampolines into `03_armcode.decoded.bin`.

    Aborts if `DISPATCH_MAGIC` is missing or if stock prologue bytes at any hook site do not
    match `GM1__V11.bin` bit-for-bit.
    """
    if len(payload) < 48:
        raise ValueError("Payload too short for 12-word GM1_DISPATCH table")
    words = struct.unpack_from("<12I", payload, 0)
    if words[0] != 0x53545231:
        raise ValueError(f"Invalid GM1_DISPATCH magic: 0x{words[0]:08x}")

    selected = list(HOOK_TABLE.keys()) if hook_names is None else hook_names
    patched = bytearray(armcode)
    records: list[dict] = []
    for name in selected:
        if name not in HOOK_TABLE:
            raise ValueError(f"Unknown hook name: {name}")
        spec = HOOK_TABLE[name]
        addr = spec["patch_addr"]
        expected = bytes.fromhex(spec["expected_orig_hex"])
        actual = bytes(patched[addr : addr + len(expected)])
        if actual != expected:
            raise ValueError(
                f"Stock prologue mismatch at {name} (0x{addr:08x}): "
                f"expected={expected.hex()} actual={actual.hex()}"
            )
        target_arm = words[spec["dispatch_word_idx"]]
        tramp = encode_thumb2_abs_jump_to_arm(addr, target_arm)
        if len(tramp) != len(expected):
            raise ValueError(
                f"Trampoline length mismatch for {name}: {len(tramp)} != {len(expected)}"
            )
        patched[addr : addr + len(tramp)] = tramp
        records.append(
            {
                "name": name,
                "patch_addr": f"0x{addr:08x}",
                "target_arm_addr": f"0x{target_arm:08x}",
                "orig_hex": expected.hex(),
                "trampoline_hex": tramp.hex(),
                "description": spec["description"],
            }
        )
    return bytes(patched), records
