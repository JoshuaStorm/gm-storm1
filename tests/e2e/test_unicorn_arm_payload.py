"""Unicorn ARMv7-A CPU emulation tests for compiled `gm1-payload.bin`."""
from __future__ import annotations

from pathlib import Path
import struct
import unittest

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_ARM, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_SP, UC_ARM_REG_LR

ROOT = Path(__file__).resolve().parents[2]
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"

CODE_BASE = 0x002D2000
CODE_SIZE = 0x00070000  # 448 KiB mapped
ARENA_BASE = 0x13000000
ARENA_SIZE = 0x00100000  # 1 MiB
SENTINEL_LR = 0x002D2FFC

# Simulated ISP RAM buffers inside pool10 arena
MOCK_SHAPER_ADDR = ARENA_BASE + 0x10000     # 3 * 256 * 2 = 1,536 bytes
MOCK_RESIDUAL_ADDR = ARENA_BASE + 0x20000   # 10 * 10 * 10 * 3 * 2 = 6,000 bytes

# ARMv7-A instruction encodings
INSN_DCCMVAC_MASK = 0xFFFF0FFF  # mcr p15, #0, rX, c7, c10, #1
INSN_DCCMVAC_VAL = 0xEE070F3A
INSN_DSB_SY = 0xF57FF04F        # dsb sy
INSN_ISB_SY = 0xF57FF06F        # isb sy


class TestUnicornArmPayload(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(PAYLOAD_BIN.is_file(), f"Missing {PAYLOAD_BIN}; build gm1-payload first")
        self.payload = PAYLOAD_BIN.read_bytes()
        self.assertLessEqual(len(self.payload), 440 * 1024, "Payload exceeds 440 KiB code cave")

        # Parse 16-byte DispatchTable at CODE_BASE
        self.magic, self.fn_entry, self.fn_clean_dcache, self.fn_upload_isp = struct.unpack_from(
            "<IIII", self.payload, 0
        )
        self.assertEqual(self.magic, 0x53545231)

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.mem_map(CODE_BASE, CODE_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        self.mu.mem_write(CODE_BASE, self.payload)

    def test_entry_returns_magic(self) -> None:
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x100)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.emu_start(self.fn_entry, SENTINEL_LR)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0x53545231)

    def test_clean_dcache_range_executes_dccmvac_dsb_isb(self) -> None:
        dccmvac_count = 0
        dsb_seen = False
        isb_seen = False

        def hook_code(uc: Uc, address: int, size: int, _user_data: object) -> None:
            nonlocal dccmvac_count, dsb_seen, isb_seen
            if size == 4:
                word = struct.unpack("<I", uc.mem_read(address, 4))[0]
                if (word & INSN_DCCMVAC_MASK) == (INSN_DCCMVAC_VAL & INSN_DCCMVAC_MASK):
                    dccmvac_count += 1
                elif word == INSN_DSB_SY:
                    dsb_seen = True
                elif word == INSN_ISB_SY:
                    isb_seen = True

        self.mu.hook_add(UC_HOOK_CODE, hook_code)
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x100)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.reg_write(UC_ARM_REG_R0, ARENA_BASE)
        self.mu.reg_write(UC_ARM_REG_R1, 128)  # 4 cache lines (32B each)

        self.mu.emu_start(self.fn_clean_dcache, SENTINEL_LR)

        self.assertEqual(dccmvac_count, 4)
        self.assertTrue(dsb_seen)
        self.assertTrue(isb_seen)

    def test_upload_isp_lut_populates_shaper_and_10x10x10_buffer_with_cache_clean(self) -> None:
        dccmvac_count = 0
        dsb_count = 0
        isb_count = 0

        def hook_code(uc: Uc, address: int, size: int, _user_data: object) -> None:
            nonlocal dccmvac_count, dsb_count, isb_count
            if size == 4:
                word = struct.unpack("<I", uc.mem_read(address, 4))[0]
                if (word & INSN_DCCMVAC_MASK) == (INSN_DCCMVAC_VAL & INSN_DCCMVAC_MASK):
                    dccmvac_count += 1
                elif word == INSN_DSB_SY:
                    dsb_count += 1
                elif word == INSN_ISB_SY:
                    isb_count += 1

        self.mu.hook_add(UC_HOOK_CODE, hook_code)
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x100)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.reg_write(UC_ARM_REG_R0, MOCK_SHAPER_ADDR)
        self.mu.reg_write(UC_ARM_REG_R1, MOCK_RESIDUAL_ADDR)

        self.mu.emu_start(self.fn_upload_isp, SENTINEL_LR)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0)

        # Verify 1D shaper registers (3 * 256 u16): [0]=0, [255]=4096 for all 3 channels
        shaper_bytes = bytes(self.mu.mem_read(MOCK_SHAPER_ADDR, 3 * 256 * 2))
        shaper_vals = struct.unpack("<768H", shaper_bytes)
        for ch in range(3):
            self.assertEqual(shaper_vals[ch * 256], 0)
            self.assertEqual(shaper_vals[ch * 256 + 255], 4096)

        # Verify 10x10x10 residual buffer (1000 * 3 u16): corner (0,0,0)=[0,0,0], (9,9,9)=[4096,4096,4096]
        res_bytes = bytes(self.mu.mem_read(MOCK_RESIDUAL_ADDR, 1000 * 3 * 2))
        res_vals = struct.unpack("<3000H", res_bytes)
        self.assertEqual(res_vals[0:3], (0, 0, 0))
        self.assertEqual(res_vals[-3:], (4096, 4096, 4096))

        # Verify DCCMVAC cleaned both shaper (1536/32 = 48 lines) + residual (ceil(6000/32) = 188 lines)
        self.assertGreaterEqual(dccmvac_count, 48 + 188)
        self.assertGreaterEqual(dsb_count, 2)
        self.assertGreaterEqual(isb_count, 2)


if __name__ == "__main__":
    unittest.main()
