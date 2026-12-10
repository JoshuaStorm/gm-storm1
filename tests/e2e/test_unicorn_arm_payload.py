"""Unicorn ARMv7-A CPU emulation smoke test for compiled `gm1-payload.bin`."""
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

# ARMv7-A instruction encodings verified from llvm-objdump
INSN_DCCMVAC_R0 = 0xEE070F3A  # mcr p15, #0, r0, c7, c10, #1
INSN_DSB_SY = 0xF57FF04F      # dsb sy
INSN_ISB_SY = 0xF57FF06F      # isb sy


class TestUnicornArmPayload(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(PAYLOAD_BIN.is_file(), f"Missing {PAYLOAD_BIN}; build gm1-payload first")
        self.payload = PAYLOAD_BIN.read_bytes()
        self.assertLessEqual(len(self.payload), 440 * 1024, "Payload exceeds 440 KiB code cave")

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.mem_map(CODE_BASE, CODE_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        self.mu.mem_write(CODE_BASE, self.payload)

    def test_entry_returns_magic(self) -> None:
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x100)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.emu_start(CODE_BASE, SENTINEL_LR)
        self.assertEqual(self.mu.reg_read(UC_ARM_REG_R0), 0x53545231)

    def test_clean_dcache_range_executes_dccmvac_dsb_isb(self) -> None:
        executed_insns: list[int] = []

        def hook_code(uc: Uc, address: int, size: int, _user_data: object) -> None:
            if size == 4:
                word = struct.unpack("<I", uc.mem_read(address, 4))[0]
                executed_insns.append(word)

        self.mu.hook_add(UC_HOOK_CODE, hook_code)
        self.mu.reg_write(UC_ARM_REG_SP, ARENA_BASE + ARENA_SIZE - 0x100)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.reg_write(UC_ARM_REG_R0, ARENA_BASE)
        self.mu.reg_write(UC_ARM_REG_R1, 128)  # 4 cache lines (32B each)

        # gm1_clean_dcache_range starts right after gm1_storm1_entry (20 bytes = 0x14)
        self.mu.emu_start(CODE_BASE + 0x14, SENTINEL_LR)

        self.assertEqual(executed_insns.count(INSN_DCCMVAC_R0), 4)
        self.assertIn(INSN_DSB_SY, executed_insns)
        self.assertIn(INSN_ISB_SY, executed_insns)


if __name__ == "__main__":
    unittest.main()
