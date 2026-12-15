"""Unicorn E2E verification of stock `03_armcode.decoded.bin` functions and Thumb-2 -> ARMv7-A trampolines."""
from __future__ import annotations

from pathlib import Path
import struct
import sys
import unittest

from unicorn import Uc, UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_ARM
from unicorn.arm_const import (
    UC_ARM_REG_C1_C0_2,
    UC_ARM_REG_FPEXC,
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
CALLER_BASE = 0x15000000  # separate RTOS stack and caller-owned buffers
ARENA_SIZE = 0x00100000
ARM_SDRAM_WINDOW_BASE = 0x33000000  # ARMv7-A window for pool10 (0x13000000 + 0x20000000)
CODE_CAVE_BASE = 0x002D2000
SENTINEL_THUMB_LR = 0x0033FFF8 | 1  # Thumb return sentinel (end of code cave, outside payload)


class TestRealFirmwareTrampoline(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(ARMCODE_BIN.is_file(), f"Missing {ARMCODE_BIN}")
        self.assertTrue(PAYLOAD_BIN.is_file(), f"Missing {PAYLOAD_BIN}")
        self.armcode = bytearray(ARMCODE_BIN.read_bytes())
        self.payload = PAYLOAD_BIN.read_bytes()
        self.armcode[CODE_CAVE_BASE : CODE_CAVE_BASE + len(self.payload)] = self.payload

        (
            self.magic,
            self.fn_entry,
            _fn_clean,
            _fn_upload,
            _fn_input,
            _fn_osd,
            self.fn_process_yuv,
        ) = struct.unpack_from("<7I", self.payload, 0)
        self.assertEqual(self.magic, 0x53545231)

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.reg_write(UC_ARM_REG_C1_C0_2, self.mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        self.mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        self.mu.mem_map(0x00000000, ARMCODE_MAP_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        self.mu.mem_map(CALLER_BASE, ARENA_SIZE)
        self.mu.mem_map(ARM_SDRAM_WINDOW_BASE, ARENA_SIZE)
        self.mu.mem_write(0x00000000, bytes(self.armcode))

    def test_stock_touch_hitbox_and_yc_addr_conv_in_real_armcode(self) -> None:
        # 1. Verify stock FUN_0001371c (Thumb-2 touch hitbox check: x in 132..510, y in 389..431)
        self.mu.reg_write(UC_ARM_REG_SP, CALLER_BASE + ARENA_SIZE - 0x200)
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
        param_addr = CALLER_BASE + 0x90000
        self.mu.mem_write(param_addr, struct.pack("<I", 0x13001234))
        self.mu.reg_write(UC_ARM_REG_SP, CALLER_BASE + ARENA_SIZE - 0x200)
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

        sp_init = CALLER_BASE + ARENA_SIZE - 0x200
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

    def test_live_yuv_capture_trampoline_over_arm_sdram_window(self) -> None:
        # 1. Convert an MN103 YUV address (0x13080000) via real stock FUN_0000823a -> 0x33080000
        param_addr = CALLER_BASE + 0x90000
        self.mu.mem_write(param_addr, struct.pack("<I", 0x13080000))
        self.mu.reg_write(UC_ARM_REG_SP, CALLER_BASE + ARENA_SIZE - 0x200)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, param_addr)
        self.mu.emu_start(0x0000823A | 1, 0x0000824A)
        arm_yuv_addr = struct.unpack("<I", self.mu.mem_read(param_addr, 4))[0]
        self.assertEqual(arm_yuv_addr, 0x33080000)

        # 2. Seed a 32x4 YUYV buffer (256 bytes) at 0x33080000 in the ARM SDRAM window
        yuyv_len = 32 * 4 * 2
        yuyv_src = bytearray(yuyv_len)
        for i in range(0, yuyv_len, 4):
            yuyv_src[i] = 128
            yuyv_src[i + 1] = 128
            yuyv_src[i + 2] = 160
            yuyv_src[i + 3] = 128
        self.mu.mem_write(arm_yuv_addr, bytes(yuyv_src))

        # 3. Patch stock FUN_00026b1a (`arm - make yc` Thumb-2) with trampoline -> gm1_process_yuv_capture
        hook_site = 0x00026B1A
        patch = trampoline.encode_thumb2_abs_jump_to_arm(hook_site, self.fn_process_yuv)
        self.mu.mem_write(hook_site, patch)

        dccmvac_hits = [0]

        def hook_code(uc: Uc, address: int, size: int, _user_data: object) -> None:
            if size == 4:
                word = struct.unpack("<I", uc.mem_read(address, 4))[0]
                if (word & 0xFFFF0FFF) == 0xEE070F3A:  # MCR p15, 0, Rt, c7, c10, 1 (DCCMVAC)
                    dccmvac_hits[0] += 1

        self.mu.hook_add(UC_HOOK_CODE, hook_code)

        sp_init = CALLER_BASE + ARENA_SIZE - 0x200
        canaries = {
            UC_ARM_REG_R4: 0x11223344,
            UC_ARM_REG_R5: 0x55667788,
            UC_ARM_REG_R6: 0x99AABBCC,
            UC_ARM_REG_R7: 0xDDEEFF00,
            UC_ARM_REG_R8: 0x13579BDF,
            UC_ARM_REG_R9: 0x2468ACE0,
            UC_ARM_REG_R10: 0xCAFEBABE,
            UC_ARM_REG_R11: 0xDEADBEEF,
            UC_ARM_REG_SP: sp_init,
        }
        for reg, val in canaries.items():
            self.mu.reg_write(reg, val)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, arm_yuv_addr)
        self.mu.reg_write(UC_ARM_REG_R1, yuyv_len)

        # Enter stock Thumb-2 hook site -> ARMv7-A gm1_process_yuv_capture -> clean Thumb-2 return
        self.mu.emu_start(hook_site | 1, SENTINEL_THUMB_LR & ~1)

        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0)
        self.assertGreaterEqual(dccmvac_hits[0], yuyv_len // 32)
        for reg, val in canaries.items():
            self.assertEqual(self.mu.reg_read(reg), val, f"Callee-saved reg {reg} clobbered!")

    def test_opt_in_patched_armcode_hooks_and_stock_fallback(self) -> None:
        # Apply the production `apply_hook_trampolines` table directly to real 03_armcode.decoded.bin
        patched_arm, records = trampoline.apply_hook_trampolines(bytes(self.armcode), self.payload)
        self.assertEqual([r["name"] for r in records], ["touch_hitbox", "pre_jpeg_yuv"])
        self.mu.mem_write(0x00000000, patched_arm)

        fn_on_input = struct.unpack_from("<12I", self.payload, 0)[4]
        sp_init = CALLER_BASE + ARENA_SIZE - 0x200

        # 1. CustomShellActive: 0x0001371c trampoline routes touch to GM-STORM1 (returns 1)
        self.mu.reg_write(UC_ARM_REG_SP, sp_init)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, 10)
        self.mu.reg_write(UC_ARM_REG_R1, 10)
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 1)

        # 2. Hold Fn1 (event_kind=1, button=7) -> StockFallbackMode
        self.mu.reg_write(UC_ARM_REG_SP, sp_init)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        self.mu.reg_write(UC_ARM_REG_R0, 1)
        self.mu.reg_write(UC_ARM_REG_R1, 7)
        self.mu.emu_start(fn_on_input, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0) & 0x3, 1)

        # 3. In StockFallbackMode: 0x0001371c transparently mirrors exact stock hitbox
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, 10)
        self.mu.reg_write(UC_ARM_REG_R1, 10)
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0)

        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, 200)
        self.mu.reg_write(UC_ARM_REG_R1, 410)
        self.mu.emu_start(0x0001371C | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 1)

        # 4. In StockFallbackMode: 0x00026b1a pre-JPEG YUV passes through untouched
        arm_yuv = ARM_SDRAM_WINDOW_BASE + 0x80000
        self.mu.mem_write(arm_yuv, bytes([128] * 64))
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, arm_yuv)
        self.mu.reg_write(UC_ARM_REG_R1, 64)
        self.mu.emu_start(0x00026B1A | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0)


if __name__ == "__main__":
    unittest.main()
