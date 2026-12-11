"""Unicorn E2E verification of stock `03_armcode.decoded.bin` functions and Thumb-2 -> ARMv7-A trampolines."""
from __future__ import annotations

from pathlib import Path
import struct
import sys
import unittest

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_ARM
from unicorn.arm_const import (
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R4,
    UC_ARM_REG_R5,
    UC_ARM_REG_R6,
    UC_ARM_REG_R7,
    UC_ARM_REG_R8,
    UC_ARM_REG_R9,
    UC_ARM_REG_R10,
    UC_ARM_REG_R11,
    UC_ARM_REG_SP,
    UC_ARM_REG_LR,
)

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "patcher"))
import trampoline  # type: ignore  # noqa: E402

ARMCODE_BIN = ROOT / "build" / "gm1-v11-decoded" / "03_armcode.decoded.bin"
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"

ARMCODE_MAP_SIZE = 0x00400000  # 4 MiB covering 0x00000000..0x003fffff (includes 0x003aa8cc RAM)
ARENA_BASE = 0x13000000
ARENA_SIZE = 0x00100000
CODE_CAVE_BASE = 0x002D2000
SENTINEL_THUMB_LR = 0x002D3FF8 | 1  # Thumb return sentinel


class TestRealFirmwareTrampoline(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(ARMCODE_BIN.is_file(), f"Missing {ARMCODE_BIN}")
        self.assertTrue(PAYLOAD_BIN.is_file(), f"Missing {PAYLOAD_BIN}")
        self.armcode = bytearray(ARMCODE_BIN.read_bytes())
        self.payload = PAYLOAD_BIN.read_bytes()
        self.armcode[CODE_CAVE_BASE : CODE_CAVE_BASE + len(self.payload)] = self.payload

        self.magic, self.fn_entry = struct.unpack_from("<II", self.payload, 0)
        self.assertEqual(self.magic, 0x53545231)

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.mem_map(0x00000000, ARMCODE_MAP_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        self.mu.mem_write(0x00000000, bytes(self.armcode))

    def test_stock_touch_hitbox_and_yc_addr_conv_in_real_armcode(self) -> None:
        # 1. Verify stock FUN_0001371c (Thumb-2 touch hitbox check: x in 132..510, y in 389..431)
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x200)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, 200)
        self.mu.reg_write(UC_ARM_REG_R1, 410)
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 1)

        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, 10)
        self.mu.reg_write(UC_ARM_REG_R1, 10)
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0)

        # 2. Verify stock FUN_0000823a (Segment_YCIn_AdrConv): maps 0x13001234 -> 0x33001234
        param_addr = ARENA_BASE + 0x90000
        self.mu.mem_write(param_addr, struct.pack("<I", 0x13001234))
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x200)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, param_addr)
        # Stop before internal printf branch at 0x0000824a (right after *param_1 store at 0x00008248)
        self.mu.emu_start(0x0000823A | 1, 0x0000824A)
        converted = struct.unpack("<I", self.mu.mem_read(param_addr, 4))[0]
        self.assertEqual(converted, 0x33001234)

    def test_thumb2_trampoline_calls_arm_payload_and_preserves_registers(self) -> None:
        # Patch stock FUN_0001371c (Thumb-2) with 8-byte jump into ARMv7-A gm1_storm1_entry
        patch = trampoline.encode_thumb2_abs_jump_to_arm(0x0001371C, self.fn_entry)
        self.mu.mem_write(0x0001371C, patch)

        sp_init = ARENA_BASE + ARENA_SIZE - 0x200
        canaries = {
            UC_ARM_REG_R4: 0x44444444,
            UC_ARM_REG_R5: 0x55555555,
            UC_ARM_REG_R6: 0x66666666,
            UC_ARM_REG_R7: 0x77777777,
            UC_ARM_REG_R8: 0x88888888,
            UC_ARM_REG_R9: 0x99999999,
            UC_ARM_REG_R10: 0xAAAAAAAA,
            UC_ARM_REG_R11: 0xBBBBBBBB,
            UC_ARM_REG_SP: sp_init,
        }
        for reg, val in canaries.items():
            self.mu.reg_write(reg, val)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)

        # Enter stock Thumb-2 address -> trampoline -> ARMv7-A gm1_storm1_entry -> return to Thumb-2 LR
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)

        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0x53545231)
        for reg, val in canaries.items():
            self.assertEqual(self.mu.reg_read(reg), val, f"Callee-saved reg {reg} clobbered!")


if __name__ == "__main__":
    unittest.main()
