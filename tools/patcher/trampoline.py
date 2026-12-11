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
