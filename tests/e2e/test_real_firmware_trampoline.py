"""Unicorn E2E verification of stock `03_armcode.decoded.bin` functions and Thumb-2 -> ARMv7-A trampolines."""
from __future__ import annotations

from pathlib import Path
import struct
import sys
import unittest

from unicorn import Uc, UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_ARM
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
    UC_ARM_REG_PC,
    UC_ARM_REG_SP,
    UC_ARM_REG_LR,
)

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "patcher"))
import trampoline  # type: ignore  # noqa: E402

ARMCODE_BIN = ROOT / "build" / "gm1-v11-decoded" / "03_armcode.decoded.bin"
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"

ARMCODE_MAP_SIZE = 0x00400000  # 4 MiB covering 0x00000000..0x003fffff (includes 0x003aa8cc RAM)
ARENA_BASE = 0x33100000        # Upper 1 MiB of pool10 in cached ARMv7-A WBWA view (L1 desc 0x00015c06)
CALLER_BASE = 0x15000000       # separate RTOS stack and caller-owned buffers
ARENA_SIZE = 0x00100000
ARM_SDRAM_WINDOW_BASE = 0x34000000  # Cached ARM SDRAM window outside pool10 (0x14000000 + 0x20000000)
CODE_CAVE_BASE = 0x002D2000
SENTINEL_THUMB_LR = 0x0033FFF8 | 1  # Thumb return sentinel (end of code cave, outside payload)


@unittest.skipUnless(ARMCODE_BIN.is_file(), f"requires local {ARMCODE_BIN.name}")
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
        # Stub Panasonic stock UniPhier L1+L2 invalidate (0x00030ac8) & clean-invalidate (0x00030af2)
        # with Thumb `bx lr` after writing armcode so Unicorn doesn't fault on 0x612c0000 L2 MMIO.
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))

    def test_stock_caller_loads_coordinates_and_resumes_after_touch(self) -> None:
        # LDRD r0,r1,[sp]; BL 0x1371c; CMP r0,#0; BEQ 0x119ee.
        self.assertEqual(self.armcode[0x11A42:0x11A4E].hex(), "dde9000101f069fe0028cfd0")
        sp = CALLER_BASE + ARENA_SIZE - 0x200
        points = [(x, y) for x in (131, 132, 509, 510) for y in (389, 390, 430, 431)]

        def replay(mu, x, y):
            resumed = []

            def stop(uc, address, size, unused):
                resumed.append(address)
                uc.emu_stop()

            hooks = [mu.hook_add(UC_HOOK_CODE, stop, begin=pc, end=pc)
                     for pc in (0x119EE, 0x11A4E)]
            mu.mem_write(sp, struct.pack("<II", x, y))
            mu.reg_write(UC_ARM_REG_SP, sp)
            mu.reg_write(UC_ARM_REG_R4, 0x13572468)
            mu.emu_start(0x11A43, SENTINEL_THUMB_LR & ~1, timeout=10000000)
            for hook in hooks:
                mu.hook_del(hook)
            self.assertEqual(len(resumed), 1, hex(mu.reg_read(UC_ARM_REG_PC)))
            self.assertEqual(mu.reg_read(UC_ARM_REG_SP), sp)
            self.assertEqual(mu.reg_read(UC_ARM_REG_R4), 0x13572468)
            return resumed[0]

        stock = [replay(self.mu, *point) for point in points]
        self.assertEqual(stock.count(0x11A4E), 4)
        patched, _ = trampoline.apply_hook_trampolines(bytes(self.armcode), self.payload)
        self.mu.mem_write(0, patched)
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        self.mu.ctl_remove_cache(0x1371C, 0x1373C)
        words = struct.unpack_from("<31I", self.payload)
        self.mu.reg_write(UC_ARM_REG_SP, sp)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        self.mu.emu_start(words[30], SENTINEL_THUMB_LR & ~1)
        self.assertEqual(replay(self.mu, 100, 300), 0x11A4E)
        self.mu.reg_write(UC_ARM_REG_R0, 1)
        self.mu.reg_write(UC_ARM_REG_R1, 7)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        self.mu.emu_start(words[4], SENTINEL_THUMB_LR & ~1)
        self.assertEqual([replay(self.mu, *point) for point in points], stock)

    def test_stock_touch_hitbox_and_yc_addr_conv_in_real_armcode(self) -> None:
        # 1. Verify stock FUN_0001371c (Thumb-2 touch hitbox check: x in 132..=509, y in 390..=430)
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

    def test_synthetic_yuv_call_over_arm_sdram_window(self) -> None:
        # 1. Convert an MN103 YUV address (0x14080000) via real stock FUN_0000823a -> 0x34080000
        param_addr = CALLER_BASE + 0x90000
        self.mu.mem_write(param_addr, struct.pack("<I", 0x14080000))
        self.mu.reg_write(UC_ARM_REG_SP, CALLER_BASE + ARENA_SIZE - 0x200)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, param_addr)
        self.mu.emu_start(0x0000823A | 1, 0x0000824A)
        arm_yuv_addr = struct.unpack("<I", self.mu.mem_read(param_addr, 4))[0]
        self.assertEqual(arm_yuv_addr, 0x34080000)

        # 2. Seed a 32x4 YUYV buffer (256 bytes) at 0x33180000 in the ARM SDRAM window
        yuyv_len = 32 * 4 * 2
        yuyv_src = bytearray(yuyv_len)
        for i in range(0, yuyv_len, 4):
            yuyv_src[i] = 128
            yuyv_src[i + 1] = 128
            yuyv_src[i + 2] = 160
            yuyv_src[i + 3] = 128
        self.mu.mem_write(arm_yuv_addr, bytes(yuyv_src))

        # 3. Synthetic Thumb caller in scratch memory, independent of stock ABI.
        hook_site = CALLER_BASE + 0x1002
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
        self.assertEqual([r["name"] for r in records], ["touch_hitbox"])
        self.mu.mem_write(0x00000000, patched_arm)
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))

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

        # The stock table initializer and its call sites must remain intact.
        self.assertEqual(patched_arm[0x26B1A:0x26CCC], self.armcode[0x26B1A:0x26CCC])
        with self.assertRaises(ValueError):
            trampoline.apply_hook_trampolines(bytes(self.armcode), self.payload, ["pre_jpeg_yuv"])

    def test_stock_arm_boot_loader_copies_code_cave_only_when_0x025c_extended(self) -> None:
        """Execute stock ARMv7-A boot copy + BSS-zero routine (`0x020c`) in Unicorn.

        Proves that:
        1. Stock `0x025c == 0x002d16b8` leaves RAM `0x002d2000` uninitialized (all 0xAA).
        2. Extending `0x025c` via `build_fw.extend_arm_boot_copy_end` causes stock `0x020c`
           to copy `gm1-payload.bin` from NOR `0x41760000 + 0x2d2000` into RAM `0x002d2000`
           byte-for-byte, while zeroing stock `.bss` (`0x00340000..0x00436d3c`) cleanly.
        """
        import build_fw  # type: ignore

        def run_boot_copy(nor_image: bytes) -> tuple[bytes, bytes]:
            mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
            # 5 MiB RAM covering 0x00000000..0x00500000 (includes .bss 0x340000..0x436d3c)
            mu.mem_map(0x00000000, 0x00500000)
            # NOR flash mapping of 03_armcode at 0x41760000 (3.5 MiB aligned)
            mu.mem_map(0x41760000, 0x00380000)
            mu.mem_write(0x41760000, nor_image)
            # Pre-seed boot stub (0x0000..0x5d68) as loaded by MN103 before releasing ARM reset
            mu.mem_write(0x00000000, nor_image[:0x5D68])
            # Fill CODE_CAVE and .bss with sentinel 0xAA to prove what gets copied vs zeroed
            mu.mem_write(CODE_CAVE_BASE, b"\xAA" * len(self.payload))
            mu.mem_write(0x00340000, b"\xAA" * 0x1000)
            mu.reg_write(UC_ARM_REG_LR, 0x00000028)
            mu.emu_start(0x0000020C, 0x00000028)
            copied = bytes(mu.mem_read(CODE_CAVE_BASE, len(self.payload)))
            bss_head = bytes(mu.mem_read(0x00340000, 0x1000))
            return copied, bss_head

        # 1. Unpatched 0x025c: stock boot loader stops at 0x002d16b8 -> CODE_CAVE stays 0xAA
        unpatched_copied, unpatched_bss = run_boot_copy(bytes(self.armcode))
        self.assertEqual(unpatched_copied, b"\xAA" * len(self.payload))
        self.assertEqual(unpatched_bss, bytes(0x1000))

        # 2. Patched 0x025c: stock boot loader copies full payload into RAM 0x002d2000 intact
        patched_nor, info = build_fw.extend_arm_boot_copy_end(
            bytes(self.armcode), CODE_CAVE_BASE + len(self.payload)
        )
        self.assertEqual(info["orig"], "0x002d16b8")
        copied, bss_head = run_boot_copy(patched_nor)
        self.assertEqual(copied, self.payload)
        self.assertEqual(bss_head, bytes(0x1000))

    def _run_boot_copy_then_main_prologue(
        self, hook_name: str
    ) -> tuple[Uc, list[int], list[int], dict[int, int]]:
        import build_fw  # type: ignore

        patched, records = trampoline.apply_hook_trampolines(
            bytes(self.armcode), self.payload, [hook_name]
        )
        self.assertEqual(len(records), 1)
        stub_end = max(CODE_CAVE_BASE + len(self.payload), int(records[0]["stub_end"]))
        patched_nor, _ = build_fw.extend_arm_boot_copy_end(patched, stub_end)

        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.reg_write(UC_ARM_REG_C1_C0_2, mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        mu.mem_map(0x00000000, 0x00500000)
        mu.mem_map(0x41760000, 0x00380000)
        mu.mem_map(ARENA_BASE, ARENA_SIZE)
        mu.mem_map(CALLER_BASE, ARENA_SIZE)
        mu.mem_write(0x41760000, patched_nor)
        mu.mem_write(0x00000000, patched_nor[:0x5D68])

        # 1. Run real stock ARM boot loader (0x020c) to copy .text/.rodata/.data + CODE_CAVE + bridge stub.
        mu.reg_write(UC_ARM_REG_LR, 0x00000028)
        mu.emu_start(0x0000020C, 0x00000028)

        # 2. Stub stock HW IRQ init 0x00005f5e & UniPhier L1+L2 inv/clean (0x30ac8/0x30af2) with Thumb `bx lr`.
        mu.mem_write(0x00005F5E, struct.pack("<H", 0x4770))
        mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        irq_init_calls: list[int] = []

        def on_irq_init(uc: Uc, address: int, _size: int, _user_data: object) -> None:
            irq_init_calls.append(address)
            self.assertEqual(uc.reg_read(UC_ARM_REG_SP) & 7, 0, "SP must be 8-byte aligned at 0x5f5e")

        mu.hook_add(UC_HOOK_CODE, on_irq_init, begin=0x00005F5E, end=0x00005F5E)

        arena_touches: list[int] = []

        def on_arena(_uc: Uc, _access: int, address: int, _size: int, _val: int, _ud: object) -> None:
            arena_touches.append(address)

        mu.hook_add(
            UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
            on_arena,
            begin=ARENA_BASE,
            end=ARENA_BASE + ARENA_SIZE - 1,
        )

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
        }
        for reg, val in canaries.items():
            mu.reg_write(reg, val)
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)

        # 3. Enter real Thumb-2 main() at 0x00005d68 -> bridge -> 0x5f5e -> resume at 0x00005d70.
        mu.emu_start(0x00005D68 | 1, 0x00005D70)
        self.assertEqual(irq_init_calls, [0x00005F5E])
        self.assertEqual(mu.reg_read(UC_ARM_REG_PC), 0x00005D70)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R1), 0x00199FA8)
        self.assertEqual(mu.reg_read(UC_ARM_REG_SP), sp_init - 8)
        saved_r4, saved_lr = struct.unpack("<II", mu.mem_read(sp_init - 8, 8))
        self.assertEqual(saved_r4, canaries[UC_ARM_REG_R4])
        self.assertEqual(saved_lr, SENTINEL_THUMB_LR)
        for reg, val in canaries.items():
            self.assertEqual(mu.reg_read(reg), val, f"Callee-saved reg {reg} clobbered!")
        return mu, irq_init_calls, arena_touches, canaries

    def test_stage0_cold_boot_passthrough_replays_real_main_with_zero_arena_touch(self) -> None:
        _mu, _calls, arena_touches, _canaries = self._run_boot_copy_then_main_prologue(
            "cold_boot_passthrough"
        )
        self.assertEqual(
            arena_touches,
            [],
            "Stage 0 cold_boot_passthrough must never read or write LUT_ARENA (0x33100000)",
        )

    def test_stage1_cold_boot_init_runs_gm1_cold_start_and_resumes_real_main(self) -> None:
        mu, _calls, arena_touches, _canaries = self._run_boot_copy_then_main_prologue(
            "cold_boot_init"
        )
        self.assertGreater(
            len(arena_touches),
            0,
            "Stage 1 cold_boot_init must initialize LUT_ARENA via gm1_cold_start",
        )
        # Verify word 44 (gm1_ipc_dispatch) is live in RAM after boot copy + cold_start.
        ipc_dispatch = struct.unpack_from("<I", self.payload, 44 * 4)[0]
        mu.reg_write(UC_ARM_REG_R0, 0)  # IPC_CMD_PING
        mu.reg_write(UC_ARM_REG_R1, 0)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        mu.emu_start(ipc_dispatch, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R0), 0x53545231)

    def test_native_gm1_ipc_ring_0x8013_routes_mn103_packet_to_gm1_ipc_native_callback(
        self,
    ) -> None:
        """Replay unmodified stock GM1 `03_armcode` IPC init, registration, ring poll, and dispatch.

        Verifies that:
        1. Stock `0x0000607c` initializes `*0x002c4dc0 = 0x003a4290` and service table `0x003a4708`.
        2. Stock `0x0002428a` accepts unused class-2 service ID `0x8013`, installs ARM-mode
           `gm1_ipc_native_callback` (word 45), sets bit 19 (`0x00080000`) at `0x93f0100c`,
           and rings MN103 doorbell `0x9c013006`.
        3. Stock `0x00024028` (`ring_poll`) -> `0x00024376` (`dispatch_ipc_msg`) dequeues real
           MN103 ring packets from `0x93f01110`, invokes `gm1_ipc_native_callback` via `blx`,
           and executes `PING` (zero arena touch), `COLD_START`, and `PREVIEW_FRAME` (with
           MN103 `0x14000100` -> ARM `0x34000100` pointer translation).
        """
        ipc_native_cb = struct.unpack_from("<I", self.payload, 45 * 4)[0]
        self.assertEqual(ipc_native_cb & 3, 0)

        # Map GM1 native shared IPC ring (0x93f01000) and doorbell MMIO page (0x9c013000).
        self.mu.mem_map(0x93F01000, 0x2000)
        self.mu.mem_map(0x9C013000, 0x1000)

        # Stub local GIC IRQ mask/ack helpers (0x60a8, 0x23d6c) with Thumb `bx lr` (0x4770).
        self.mu.mem_write(0x000060A8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00023D6C, struct.pack("<H", 0x4770))

        sp = CALLER_BASE + ARENA_SIZE - 0x400

        def call_thumb(addr: int, r0: int = 0, r1: int = 0) -> int:
            self.mu.reg_write(UC_ARM_REG_SP, sp)
            self.mu.reg_write(UC_ARM_REG_R0, r0)
            self.mu.reg_write(UC_ARM_REG_R1, r1)
            self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
            self.mu.emu_start(addr | 1, SENTINEL_THUMB_LR & ~1)
            return self.mu.reg_read(UC_ARM_REG_R0)

        # 1. Run stock ipc_init (0x0000607c).
        self.assertEqual(call_thumb(0x0000607C), 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(0x002C4DC0, 4))[0], 0x003A4290)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(0x003A4290 + 0x474, 4))[0], 0x003A4708)

        # 2. Register unused service ID 0x8013 -> gm1_ipc_native_callback via stock 0x0002428a.
        self.assertEqual(call_thumb(0x0002428A, 0x8013, ipc_native_cb), 0)
        self.assertEqual(
            struct.unpack("<I", self.mu.mem_read(0x003A4708 + 19 * 4, 4))[0],
            ipc_native_cb,
        )
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(0x93F0100C, 4))[0], 1 << 19)
        self.assertEqual(struct.unpack("<H", self.mu.mem_read(0x9C013006, 2))[0], 1)

        # Trace every invocation of gm1_ipc_native_callback and record its return value at 0x243ae.
        cb_returns: list[int] = []

        def on_after_blx(uc: Uc, _addr: int, _size: int, _ud: object) -> None:
            cb_returns.append(uc.reg_read(UC_ARM_REG_R0))

        self.mu.hook_add(UC_HOOK_CODE, on_after_blx, begin=0x000243AE, end=0x000243AE)

        arena_touches: list[int] = []

        def on_arena(_uc: Uc, _acc: int, addr: int, _sz: int, _val: int, _ud: object) -> None:
            arena_touches.append(addr)

        h_arena = self.mu.hook_add(
            UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
            on_arena,
            begin=ARENA_BASE,
            end=ARENA_BASE + ARENA_SIZE - 1,
        )

        # 3. Enqueue a real MN103 PING packet (service 0x8013, len 8, cmd=0, arg=0) in ring 0 (0x93f01110).
        self.mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 12))
        self.mu.mem_write(0x93F01118, struct.pack("<HHII", 0x8013, 8, 0, 0))
        call_thumb(0x00024028)
        self.assertEqual(struct.unpack("<IHH", self.mu.mem_read(0x93F01110, 8)), (768, 12, 12))
        self.assertEqual(cb_returns, [0x53545231])
        self.assertEqual(arena_touches, [], "Native IPC 0x8013 PING must not touch LUT_ARENA")
        self.mu.hook_del(h_arena)

        # 4. Enqueue COLD_START (cmd=1) + PREVIEW_FRAME (cmd=4, MN103 ptr 0x14000100 -> ARM 0x34000100).
        desc_arm = ARM_SDRAM_WINDOW_BASE + 0x100
        frame_arm = ARM_SDRAM_WINDOW_BASE + 0x1000
        w, h = 16, 16
        nbytes = w * h * 2
        self.mu.mem_write(frame_arm, bytes([128, 128, 128, 128]) * (w * h // 2))
        self.mu.mem_write(
            desc_arm, struct.pack("<5I4sI", frame_arm, nbytes, w, h, w * 2, b"YUYV", 1)
        )
        self.mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 24))
        self.mu.mem_write(0x93F01118, struct.pack("<HHII", 0x8013, 8, 1, 0))
        self.mu.mem_write(0x93F01124, struct.pack("<HHII", 0x8013, 8, 4, 0x14000100))
        call_thumb(0x00024028)
        self.assertEqual(struct.unpack("<IHH", self.mu.mem_read(0x93F01110, 8)), (768, 24, 24))
        self.assertEqual(len(cb_returns), 3)
        self.assertEqual(cb_returns[1], 0x53545231)  # COLD_START -> STR1
        self.assertNotEqual(cb_returns[2], 0xFFFFFFFF)  # PREVIEW_FRAME succeeded

    def test_task1_ipc_register_0x8013_boot_copy_registers_and_dispatches_live_packet(
        self,
    ) -> None:
        """Boot-copy + uITRON Task 1 (`0x00007fa0`) auto-registration of `0x8013` -> `gm1_ipc_native_callback`.

        Proves that combining `cold_boot_passthrough` (`0x0033FE00`) and `ipc_register_0x8013`
        (`0x0033FE40`) copies cleanly via extended `[0x025c]`, runs unmodified stock Task 1
        registration of `0x8012`, automatically registers `0x8013` via stock `0x000154ac`,
        resumes Task 1 at `0x0000a040` with stack/registers intact, and dispatches a live
        `0x8013` `PING` packet from `0x93f01110` with zero `LUT_ARENA` touch.
        """
        import build_fw  # type: ignore

        patched, records = trampoline.apply_hook_trampolines(
            bytes(self.armcode), self.payload, ["cold_boot_passthrough", "ipc_register_0x8013"]
        )
        max_stub_end = max(int(r["stub_end"]) for r in records)
        patched_nor, _ = build_fw.extend_arm_boot_copy_end(patched, max_stub_end)

        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.reg_write(UC_ARM_REG_C1_C0_2, mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        mu.mem_map(0x00000000, 0x00500000)
        mu.mem_map(0x41760000, 0x00380000)
        mu.mem_map(ARENA_BASE, ARENA_SIZE)
        mu.mem_write(0x00030AF0, struct.pack("<H", 0x4770))
        mu.mem_map(CALLER_BASE, ARENA_SIZE)
        mu.mem_map(0x93F01000, 0x2000)
        mu.mem_map(0x9C013000, 0x1000)
        mu.mem_write(0x41760000, patched_nor)
        mu.mem_write(0x00000000, patched_nor[:0x5D68])

        # 1. Run stock ARM boot copy (0x020c) -> copies payload + both bridge stubs from NOR.
        mu.reg_write(UC_ARM_REG_LR, 0x00000028)
        mu.emu_start(0x0000020C, 0x00000028)

        # 2. Stub GIC helpers (0x60a8, 0x23d6c), Task 1 sub-init (0xa024), uITRON mutex
        #    lock/unlock (0x153e0, 0x15542), and uITRON sns_ctx() (ARM 0x19ecd8) to return 0.
        ret0_thumb = struct.pack("<HH", 0x2000, 0x4770)
        for stub_pc in (0x000060A8, 0x00023D6C, 0x0000A024, 0x000153E0, 0x00015542, 0x00030AF0):
            mu.mem_write(stub_pc, ret0_thumb)
        mu.mem_write(0x0019ECD8, bytes.fromhex("0000a0e31eff2fe1"))  # ARM: mov r0, #0; bx lr

        sp_init = CALLER_BASE + ARENA_SIZE - 0x400
        # Initialize stock IPC context (0x0000607c).
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        mu.emu_start(0x0000607C | 1, SENTINEL_THUMB_LR & ~1)

        # Monitor LUT_ARENA: neither Task 1 registration nor 0x8013 PING may touch LUT_ARENA.
        arena_touches: list[int] = []

        def on_arena(_uc: Uc, _acc: int, addr: int, _sz: int, _val: int, _ud: object) -> None:
            arena_touches.append(addr)

        mu.hook_add(
            UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
            on_arena,
            begin=ARENA_BASE,
            end=ARENA_BASE + ARENA_SIZE - 1,
        )

        # 3. Run real uITRON Task 1 entry (0x00007fa0) until stock loop entry (0x0000a040).
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_R4, 0x44556677)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        mu.emu_start(0x00007FA0 | 1, 0x0000A040)

        self.assertEqual(mu.reg_read(UC_ARM_REG_PC), 0x0000A040)
        self.assertEqual(mu.reg_read(UC_ARM_REG_SP), sp_init)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R4), 0x44556677)
        self.assertEqual(mu.reg_read(UC_ARM_REG_LR), SENTINEL_THUMB_LR)

        # Both stock 0x8012 (0x00030b4f) and GM-STORM1 0x8013 (word 45) must be registered!
        ipc_native_cb = struct.unpack_from("<I", self.payload, 45 * 4)[0]
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x003A4708 + 18 * 4, 4))[0], 0x00030B4F)
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x003A4708 + 19 * 4, 4))[0], ipc_native_cb)
        self.assertEqual(
            struct.unpack("<I", mu.mem_read(0x93F0100C, 4))[0],
            (1 << 18) | (1 << 19),
        )

        # 4. Dispatch a live 12-byte 0x8013 PING packet with synchronous reply mailbox through ring_poll.
        mu.mem_map(ARM_SDRAM_WINDOW_BASE, ARENA_SIZE)
        reply_arm = ARM_SDRAM_WINDOW_BASE + 0x800
        reply_mn103 = 0x14000800
        mu.mem_write(reply_arm, struct.pack("<II", 0, 0))
        cb_returns: list[int] = []

        def on_after_blx(uc: Uc, _addr: int, _size: int, _ud: object) -> None:
            cb_returns.append(uc.reg_read(UC_ARM_REG_R0))

        mu.hook_add(UC_HOOK_CODE, on_after_blx, begin=0x000243AE, end=0x000243AE)
        mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 16))
        mu.mem_write(0x93F01118, struct.pack("<HHIII", 0x8013, 12, 0, 0, reply_mn103))
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        mu.emu_start(0x00024028 | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(cb_returns, [0x53545231])
        self.assertEqual(struct.unpack("<II", mu.mem_read(reply_arm, 8)), (0x53545231, 0x53545231))
        self.assertEqual(arena_touches, [], "Task 1 0x8013 auto-register + PING must not touch LUT_ARENA")

        # 5. Stage 3a/3b end-to-end replay: run COLD_START then dispatch exact MN103 Stage 3a packet
        #    [IPC_CMD_EXPORT_GM1_ISP_LUT (7), 0xB31FF040, 0xB31FF000] into ARM WBWA 0x331FF000
        #    (flushed through stock 0x00030af3 L1 + UniPhier L2 clean-invalidate on hardware).
        mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        mu.mem_write(0x331FF000, struct.pack("<II", 0xDEADBEEF, 0x11223344))  # dirty pre-boot mailbox
        mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 12))
        mu.mem_write(0x93F01118, struct.pack("<HHII", 0x8013, 8, 1, 0))  # COLD_START
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        mu.emu_start(0x00024028 | 1, SENTINEL_THUMB_LR & ~1)
        # Stage 3b cold_start pre-bakes 6 recipes into 0x331FB000..0x331FE600 and writes [0, STR1].
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF000, 8)), (0, 0x53545231))

        # Send Stage 3a EXPORT_GM1_ISP_LUT packet targeting 0xB31FF040 with reply at 0xB31FF000.
        mu.mem_write(0x331FF000, struct.pack("<II", 0, 0))
        mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 16))
        mu.mem_write(0x93F01118, struct.pack("<HHIII", 0x8013, 12, 7, 0xB31FF040, 0xB31FF000))
        mu.reg_write(UC_ARM_REG_SP, sp_init)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        mu.emu_start(0x00024028 | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(cb_returns[-1], 0)
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF000, 8)), (0, 0x53545231))

        # Validate the exported 2,284-byte canonical GM1 8-bank 9x9x9 table at 0x331FF040.
        table = bytes(mu.mem_read(0x331FF040, 2284))
        self.assertEqual(table[221], 0, "Odd bank-0 pad byte at offset 221 must be zero")
        counts = (125, 100, 100, 80, 100, 80, 80, 64)
        cursor = 96
        for bank, expected_count in enumerate(counts):
            cnt, pad, first_ptr, packed_ptr = struct.unpack_from("<HHII", table, bank * 12)
            self.assertEqual(cnt, expected_count)
            self.assertEqual(pad, 0)
            self.assertEqual(first_ptr, 0xB31FF040 + cursor)
            self.assertTrue(all(b <= 63 for b in table[cursor : cursor + cnt]))
            cursor += cnt + (cnt & 1)
            self.assertEqual(packed_ptr, 0xB31FF040 + cursor)
            words = struct.unpack_from(f"<{cnt}H", table, cursor)
            self.assertTrue(all(w <= 4095 for w in words))
            cursor += cnt * 2
        self.assertEqual(cursor, 2284)

        # 6. Stage 4a + 4b + 5 end-to-end replay through real 0x8013 IPC ring:
        #    Track every call to stock UniPhier L1+L2 invalidate (0x00030ac8) and
        #    clean-invalidate (0x00030af2) with their (r0=addr, r1=len) arguments.
        inv_calls: list[tuple[int, int]] = []
        cln_calls: list[tuple[int, int]] = []

        def on_inv(uc: Uc, _addr: int, _sz: int, _ud: object) -> None:
            inv_calls.append((uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))

        def on_cln(uc: Uc, _addr: int, _sz: int, _ud: object) -> None:
            cln_calls.append((uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))

        mu.hook_add(UC_HOOK_CODE, on_inv, begin=0x00030AC8, end=0x00030AC8)
        mu.hook_add(UC_HOOK_CODE, on_cln, begin=0x00030AF2, end=0x00030AF2)
        mu.ctl_remove_cache(0x00030000, 0x00031000)

        def send_ipc12(cmd: int, arg: int, reply_mn103: int = 0xB31FF000) -> int:
            mu.mem_write(0x331FF000, struct.pack("<II", 0, 0))
            mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 16))
            mu.mem_write(0x93F01118, struct.pack("<HHIII", 0x8013, 12, cmd, arg, reply_mn103))
            mu.reg_write(UC_ARM_REG_SP, sp_init)
            mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
            mu.emu_start(0x00024028 | 1, SENTINEL_THUMB_LR & ~1)
            return cb_returns[-1]

        # 6a. Stage 4a: Stage a CRC32-signed 512B STORM1_CFG.BIN at 0x331FEA00 (MN103 0xB31FEA00)
        #     assigning TriX400 (10, B&W) to Slot 0 (Photo Style 1), FujiVelvia50 (9) to Slot 1,
        #     GameBoy1998 (14, green) to Slot 2 (Photo Style 3), KodakGold200 (7) to Slot 3,
        #     and ClassicNeg (5) to Slot 4, with ModeB_SoftwareNeon on Slot 0 for Stage 5.
        import make_storm1_cfg  # type: ignore

        slot0_before = bytes(mu.mem_read(0x331FB000, 2284))
        slot2_before = bytes(mu.mem_read(0x331FB000 + 2 * 0x900, 2284))
        cfg_bytes = make_storm1_cfg.encode_storm1_cfg(
            [
                make_storm1_cfg.SlotSpec(lut_index=10, contrast=10, engine_mode=1),  # TriX400 ModeB
                make_storm1_cfg.SlotSpec(lut_index=9),   # FujiVelvia50
                make_storm1_cfg.SlotSpec(lut_index=14),  # GameBoy1998
                make_storm1_cfg.SlotSpec(lut_index=7),   # KodakGold200
                make_storm1_cfg.SlotSpec(lut_index=5),   # ClassicNeg
            ],
            active_slot=0,
        )
        mu.mem_write(0x331FEA00, cfg_bytes)
        inv_calls.clear()
        cln_calls.clear()
        self.assertEqual(send_ipc12(8, 0xB31FEA00), 0)
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF000, 8)), (0, 0x53545231))
        self.assertIn((0x331FEA00, 512), inv_calls, "Stage 4a must invalidate 512B STORM1_CFG.BIN")
        self.assertIn((0x331FB000, 6 * 0x900), cln_calls, "Stage 4a must clean+invalidate 6-recipe bank without touching OSD1")
        slot0_after = bytes(mu.mem_read(0x331FB000, 2284))
        slot2_after = bytes(mu.mem_read(0x331FB000 + 2 * 0x900, 2284))
        self.assertNotEqual(slot0_after, slot0_before, "Slot 0 (Photo Style 1) must update to TriX400")
        self.assertNotEqual(slot2_after, slot2_before, "Slot 2 (Photo Style 3) must update to GameBoy1998")

        # Corrupting 1 byte of STORM1_CFG.BIN must fail CRC32 (status 1) without mutating the bank.
        bad_cfg = bytearray(cfg_bytes)
        bad_cfg[20] ^= 0xFF
        mu.mem_write(0x331FEA00, bytes(bad_cfg))
        self.assertEqual(send_ipc12(8, 0xB31FEA00), 1)
        self.assertEqual(bytes(mu.mem_read(0x331FB000, 2284)), slot0_after)

        # 6b. Stage 4b: Render 720x480 ARGB8888 HUD into external SDRAM 0x34200000 (MN103 0x14200000)
        osd_arm = 0x34200000
        osd_mn103 = 0x14200000
        osd_bytes = 720 * 480 * 4
        mu.mem_map(osd_arm, 0x200000)
        cln_calls.clear()
        drawn = send_ipc12(9, osd_mn103)
        self.assertGreater(drawn, 1000, "Stage 4b OSD render must draw visible HUD pixels")
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF000, 8)), (drawn, 0x53545231))
        self.assertIn((osd_arm, osd_bytes), cln_calls, "Stage 4b must L1+L2 clean rendered OSD plane")
        osd_sample = bytes(mu.mem_read(osd_arm, 720 * 40 * 4))
        self.assertTrue(any(b != 0 for b in osd_sample), "Stage 4b OSD top bar must contain non-zero ARGB pixels")

        # 6c. Stage 5: Pre-JPEG YUYV still grading (IPC_CMD_CAPTURE_FRAME = 3) with L1+L2 inv & clean
        w, h = 64, 48
        yuyv_bytes = w * h * 2
        yuyv_arm = ARM_SDRAM_WINDOW_BASE + 0x10000
        desc_arm = ARM_SDRAM_WINDOW_BASE + 0x1000
        desc_mn103 = 0x14001000
        # Vibrant blue/red YUYV pattern that TriX400 monochrome ModeB will neutralize to U/V ~ 128
        raw_yuyv = bytes([160, 210, 160, 60] * (w * h // 2))
        mu.mem_write(yuyv_arm, raw_yuyv)
        # CameraFrame: { data, bytes, width, height, stride, format='YUYV', owner=1 }
        cam_desc = struct.pack("<IIIIIII", yuyv_arm, yuyv_bytes, w, h, w * 2, int.from_bytes(b"YUYV", "little"), 1)
        mu.mem_write(desc_arm, cam_desc)
        inv_calls.clear()
        cln_calls.clear()
        stage_mask = send_ipc12(3, desc_mn103)
        self.assertNotIn(stage_mask, (0xFFFFFFFF, 0xFFFFFFFE))
        self.assertIn((desc_arm, 128), inv_calls, "Stage 5 must invalidate CameraFrame descriptor (128B L2-aligned)")
        self.assertIn((yuyv_arm, yuyv_bytes), inv_calls, "Stage 5 must invalidate pre-JPEG YUYV frame")
        self.assertIn((yuyv_arm, yuyv_bytes), cln_calls, "Stage 5 must clean+invalidate graded YUYV frame")
        graded_yuyv = bytes(mu.mem_read(yuyv_arm, yuyv_bytes))
        self.assertNotEqual(graded_yuyv, raw_yuyv, "Stage 5 ModeB must visibly grade YUYV still pixels")
        # TriX400 is monochrome: U and V channels should move tightly toward neutral 128!
        u_vals = graded_yuyv[1::4]
        v_vals = graded_yuyv[3::4]
        self.assertTrue(all(abs(u - 128) <= 8 for u in u_vals), f"Expected neutral U for TriX400, got {set(u_vals)}")
        self.assertTrue(all(abs(v - 128) <= 8 for v in v_vals), f"Expected neutral V for TriX400, got {set(v_vals)}")

        # 6d. Stage 6: Interactive shell (Q.MENU opens right-half 16-bit ARGB4444 UI with
        #     transparent left-half live view, DOWN updates live ISP bank 0, DISP closes cleanly).
        fb16_arm = 0x34300000
        fb16_mn103 = 0x14300000
        fb16_w, fb16_h, fb16_stride = 720, 480, 720 * 2
        # Point live "OSD1" descriptor (0x331FEC40) at 16-bit ARGB4444 framebuffer, Photo Style 1.
        osd1_desc = struct.pack(
            "<10I", 0x4F534431, 0, 6, fb16_mn103, fb16_stride, 0, 0, fb16_w, fb16_h, 1
        )
        mu.mem_write(0x331FEC40, osd1_desc)
        # Simulate MN103 opening shell via GM1 Q.MENU (10), seq=1.
        mu.mem_write(0x331FECC0, struct.pack("<IIII", 1, 10, 1, 0))
        drawn_s6 = send_ipc12(10, 0)
        self.assertGreater(drawn_s6, 10000, "Stage 6 open must render full right-half ARGB4444 UI")
        # Left half must be transparent (0x0000) so live camera feed shows through; right half opaque.
        row_mid = bytes(mu.mem_read(fb16_arm + 240 * fb16_stride, fb16_stride))
        self.assertEqual(row_mid[: 350 * 2], bytes(350 * 2), "Left half must stay transparent for Live View")
        self.assertTrue(any(b != 0 for b in row_mid[370 * 2 :]), "Right half must contain crisp ARGB4444 UI")

        # Simulate DOWN (6) press (seq=2) -> selects next recipe and live-rebakes ISP bank 0
        # (instant on cached default recipes, or after the 15-tick debounce for custom params).
        bank0_before = bytes(mu.mem_read(0x331FB000, 2284))
        mu.mem_write(0x331FECC0, struct.pack("<IIII", 1, 6, 2, 0))
        drawn_s6_down = send_ipc12(10, 0)
        self.assertGreater(drawn_s6_down, 10000)
        for _ in range(15):
            if bytes(mu.mem_read(0x331FB000, 2284)) != bank0_before:
                break
            send_ipc12(10, 0)
        bank0_after = bytes(mu.mem_read(0x331FB000, 2284))
        self.assertNotEqual(bank0_after, bank0_before, "Stage 6 DOWN must live-rebake active ISP bank 0")

        # Simulate DOWN release (0x00020006, seq=3) -> ignored without moving cursor or re-baking!
        mu.mem_write(0x331FECC0, struct.pack("<IIII", 1, 0x00020006, 3, 0))
        self.assertEqual(send_ipc12(10, 0), 1)
        self.assertEqual(bytes(mu.mem_read(0x331FB000, 2284)), bank0_after)

        # Simulate DISP (0x0A) key (seq=4) -> clears shell_active=0 and restores transparent OSD plane!
        mu.mem_write(0x331FECC0, struct.pack("<IIII", 1, 0x0A, 4, 0))
        self.assertEqual(send_ipc12(10, 0), 0)
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FECC0, 4))[0], 0)
        row_mid_closed = bytes(mu.mem_read(fb16_arm + 240 * fb16_stride, fb16_stride))
        self.assertEqual(row_mid_closed, bytes(fb16_stride), "Closing Stage 6 must clear OSD plane to transparent")

    def test_stage4a_task1_mailbox_poller_reloads_cfg_on_ckpt5(self) -> None:
        """Stage 4a Task 1 poller (`ipc_register_0x8013_poller` at 0x7fb0) in Unicorn:
        proves register(0x8013) -> stock 0x0000a040 (act_tsk(47)) -> os_sleep_ms(500) ->
        ckpt==5 reload of A:\\STORM1.CFG + generic SDRAM cmd mailbox -> ckpt==6 -> os_sleep_ms(50)."""
        patched_arm, records = trampoline.apply_hook_trampolines(
            bytes(self.armcode),
            self.payload,
            hook_names=["cold_boot_init", "ipc_register_0x8013_poller"],
        )
        self.assertEqual(len(records), 2)
        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.reg_write(UC_ARM_REG_C1_C0_2, mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        mu.mem_map(0x00000000, 0x00600000)
        mu.mem_map(0x33100000, 0x00100000)
        mu.mem_map(0x93F00000, 0x00010000)
        mu.mem_write(0x00000000, patched_arm)
        mu.mem_write(CODE_CAVE_BASE, self.payload)

        # Stub stock cache helpers (0x00030ac8 inv, 0x00030af2 clean+inv), register_ipc_handler
        # (0x000154ac), act_tsk(47) (0x0000a040), and os_sleep_ms (0x000e1d1e) as Thumb bx lr.
        bx_lr = struct.pack("<HH", 0x2000, 0x4770)  # movs r0, #0; bx lr
        for stub_addr in (0x00030AC8, 0x00030AF2, 0x000154AC, 0x0000A040, 0x000E1D1E):
            mu.mem_write(stub_addr, bx_lr)

        events: list[tuple] = []
        sleep_calls: list[int] = []
        inv_calls: list[tuple[int, int]] = []
        cln_calls: list[tuple[int, int]] = []

        def on_reg(uc, addr, size, ud):
            events.append(("reg", uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))

        def on_a040(uc, addr, size, ud):
            events.append(("a040",))

        def on_sleep(uc, addr, size, ud):
            ms = uc.reg_read(UC_ARM_REG_R0)
            sleep_calls.append(ms)
            events.append(("sleep", ms))
            # Return 0 on first call (500 ms boot delay) so the loop runs once, then 1 on 50 ms to exit!
            if len(sleep_calls) >= 2:
                uc.reg_write(UC_ARM_REG_R0, 1)
                uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

        def on_inv(uc, addr, size, ud):
            inv_calls.append((uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))

        def on_cln(uc, addr, size, ud):
            cln_calls.append((uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))

        mu.hook_add(UC_HOOK_CODE, on_reg, begin=0x000154AC, end=0x000154AC)
        mu.hook_add(UC_HOOK_CODE, on_a040, begin=0x0000A040, end=0x0000A040)
        mu.hook_add(UC_HOOK_CODE, on_sleep, begin=0x000E1D1E, end=0x000E1D1E)
        mu.hook_add(UC_HOOK_CODE, on_inv, begin=0x00030AC8, end=0x00030AC8)
        mu.hook_add(UC_HOOK_CODE, on_cln, begin=0x00030AF2, end=0x00030AF2)

        # 1. Run gm1_cold_start to initialize LUT_ARENA + default 6-recipe banks.
        words = struct.unpack_from("<46I", self.payload, 0)
        sp_top = 0x00439640  # real Task 1 8 KiB stack top
        mu.reg_write(UC_ARM_REG_SP, sp_top)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        mu.emu_start(words[30], SENTINEL_THUMB_LR & ~1)
        slot0_before = bytes(mu.mem_read(0x331FB000, 2284))
        slot2_before = bytes(mu.mem_read(0x331FB000 + 2 * 0x900, 2284))

        # 2. Simulate MN103 Stage 4a hardware-verified ckpt == 5 + A:\STORM1.CFG at 0x331FEA00
        #    AND a generic SDRAM mailbox PING command at 0x331FF024 -> reply 0xB31FF010!
        import make_storm1_cfg  # type: ignore

        cfg_bytes = make_storm1_cfg.encode_storm1_cfg(
            [
                make_storm1_cfg.SlotSpec(lut_index=10),  # TriX400 B&W -> Photo Style 1 (Vivid)
                make_storm1_cfg.SlotSpec(lut_index=9),   # FujiVelvia50
                make_storm1_cfg.SlotSpec(lut_index=14),  # GameBoy1998 -> Photo Style 3 (Monochrome)
                make_storm1_cfg.SlotSpec(lut_index=7),   # KodakGold200
                make_storm1_cfg.SlotSpec(lut_index=5),   # ClassicNeg
            ],
            active_slot=0,
        )
        mu.mem_write(0x331FEA00, cfg_bytes)
        mu.mem_write(0x331FF000, struct.pack("<IIII", 0, 0, 0, 0))
        mu.mem_write(0x331FF010, struct.pack("<II", 0, 0))
        mu.mem_write(0x331FF020, struct.pack("<IIIII", 5, 0, 0, 0xB31FF010, 1))

        # 3. Enter patched Task 1 tail at 0x00007fb0 (with r4, lr pushed on stack as at 0x7fa0).
        inv_calls.clear()
        cln_calls.clear()
        mu.reg_write(UC_ARM_REG_SP, sp_top - 8)
        mu.mem_write(sp_top - 8, struct.pack("<II", 0x11223344, SENTINEL_THUMB_LR))
        mu.reg_write(UC_ARM_REG_R4, 0)
        mu.emu_start(0x00007FB0 | 1, SENTINEL_THUMB_LR & ~1)

        self.assertEqual(events[:3], [("reg", 0x8013, words[45]), ("a040",), ("sleep", 5)])
        self.assertEqual(sleep_calls, [5, 2])
        self.assertEqual(mu.reg_read(UC_ARM_REG_R4), 0x11223344, "Task 1 r4 must be preserved")
        self.assertEqual(mu.reg_read(UC_ARM_REG_SP), sp_top, "Task 1 sp must be balanced")
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF000, 8)), (0, 0x53545231))
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FF020, 4))[0], 6, "ckpt must advance 5 -> 6")
        self.assertEqual(struct.unpack("<II", mu.mem_read(0x331FF010, 8)), (0x53545231, 0x53545231))
        self.assertIn((0x331FF000, 128), inv_calls)
        self.assertIn((0x331FEA00, 512), inv_calls)
        self.assertIn((0x331FB000, 6 * 0x900), cln_calls)
        self.assertNotEqual(bytes(mu.mem_read(0x331FB000, 2284)), slot0_before, "Vivid bank must update to TriX400")
        self.assertNotEqual(bytes(mu.mem_read(0x331FB000 + 2 * 0x900, 2284)), slot2_before, "Monochrome bank must update to GameBoy1998")

        # 4. Stage 4b: Verify live "OSD1" descriptor (0x331FEC40) renders 32px banner for BOTH
        #    32-bit (720x480, stride=2880) and 16-bit (640x480, stride=1280) planes without
        #    touching rows >= 32, and flushes exactly 32 * stride bytes via 0x00030AF2!
        osd_arm = 0x34400000
        mu.mem_map(osd_arm, 0x200000)
        for idx, (w, h, stride, style) in enumerate([(720, 480, 2880, 1), (640, 480, 1280, 3)]):
            mu.mem_write(osd_arm, b"\x55" * (stride * 40))
            mu.mem_write(
                0x331FEC40,
                struct.pack("<10I", 0x4F534431, 0, 6, 0x14400000, stride, 0, 0, w, h, style),
            )
            cln_calls.clear()
            mu.reg_write(UC_ARM_REG_R0, 9)  # IPC_CMD_RENDER_OSD_BUFFER
            mu.reg_write(UC_ARM_REG_R1, 0xB31FEC40)
            mu.reg_write(UC_ARM_REG_SP, sp_top)
            mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
            mu.emu_start(words[44], SENTINEL_THUMB_LR & ~1)
            self.assertEqual(mu.reg_read(UC_ARM_REG_R0), w * 32)
            self.assertIn((osd_arm, 32 * stride), cln_calls)
            bar_data = bytes(mu.mem_read(osd_arm, 32 * stride))
            below_data = bytes(mu.mem_read(osd_arm + 32 * stride, 8 * stride))
            self.assertNotEqual(bar_data, b"\x55" * (32 * stride), f"Banner {idx} must draw HUD pixels")
            self.assertEqual(below_data, b"\x55" * (8 * stride), f"Banner {idx} must not touch rows >= 32")

        # 5. Stage 5: Verify pre-JPEG full-res still grading ("YC51" at 0x331FED00, own 128B L2
        #    line disjoint from Stage 6 0x331FECC0!) runs inside Task 1 poller, flushes via
        #    0x00030AF2, clears magic, and writes STR1 at 0x331FED1C!
        import zlib
        cfg_fx = bytearray(cfg_bytes)
        p0 = 16 + 2 + 24
        cfg_fx[p0 + 12] = 1  # GrainAlgorithm::SilverHalide
        cfg_fx[p0 + 13] = 2  # GrainStrength::Strong
        cfg_fx[p0 + 33] = 1  # DateStampMode::Quartz90s
        struct.pack_into("<I", cfg_fx, 508, zlib.crc32(cfg_fx[:508]) & 0xFFFFFFFF)
        mu.mem_write(0x331FEA00, bytes(cfg_fx))
        mu.reg_write(UC_ARM_REG_R0, 0x331FEA00)
        mu.reg_write(UC_ARM_REG_R1, 512)
        mu.reg_write(UC_ARM_REG_SP, sp_top)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        mu.emu_start(words[21], SENTINEL_THUMB_LR & ~1)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R0), 0)

        y_arm = 0x34800000
        y_mn103 = 0x14800000
        w5, h5, stride5 = 256, 240, 256
        mu.mem_map(y_arm, 0x100000)
        raw_y = bytes([128] * (stride5 * h5))
        mu.mem_write(y_arm, raw_y)
        mu.mem_write(
            0x331FED00,
            struct.pack("<8I", 0x59433531, y_mn103, stride5, w5, h5, 57, 1, 0),
        )
        inv_calls.clear()
        cln_calls.clear()
        sleep_calls.clear()
        mu.reg_write(UC_ARM_REG_SP, sp_top - 8)
        mu.mem_write(sp_top - 8, struct.pack("<II", 0x11223344, SENTINEL_THUMB_LR))
        mu.emu_start(0x00007FB0 | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED00, 4))[0], 0, "YC51 magic must clear")
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED1C, 4))[0], 0x53545231, "done_magic must be STR1")
        graded_y = bytes(mu.mem_read(y_arm, stride5 * h5))
        self.assertNotEqual(graded_y, raw_y, "Stage 5 must apply grain + date stamp to Y plane")
        self.assertGreaterEqual(max(graded_y[stride5 * (h5 - 20) :]), 232, "Bottom-right '26 12 31 date stamp must be drawn")
        self.assertTrue(any(addr >= y_arm and addr < y_arm + stride5 * h5 for addr, _ in cln_calls))

        # 5b. Stage 5 NV16 full FX pipeline: enable GlitchRack PinMatrix on Slot 0 and confirm BOTH
        #     the Y plane and interleaved UV plane are graded + cleaned via the poller for every
        #     accepted GM1 YC semi-planar job format (17/49/57), even with non-zero upper 16 bits.
        cfg_glitch = bytearray(cfg_bytes)
        cfg_glitch[p0 + 15] = 0x20  # enable GlitchLayer::PinMatrix (bit 5)
        cfg_glitch[p0 + 16] = 0x00
        struct.pack_into("<I", cfg_glitch, 508, zlib.crc32(cfg_glitch[:508]) & 0xFFFFFFFF)
        mu.mem_write(0x331FEA00, bytes(cfg_glitch))
        mu.reg_write(UC_ARM_REG_R0, 0x331FEA00)
        mu.reg_write(UC_ARM_REG_R1, 512)
        mu.reg_write(UC_ARM_REG_SP, sp_top)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        mu.emu_start(words[21], SENTINEL_THUMB_LR & ~1)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R0), 0)

        uv_arm = 0x34900000
        uv_mn103 = 0x14900000
        mu.mem_map(uv_arm, 0x100000)
        raw_y = bytes(((i * 7) ^ (i >> 3)) & 0xFF for i in range(stride5 * h5))
        raw_uv = bytes(((i * 13 + 64) ^ (i >> 2)) & 0xFF for i in range(stride5 * h5))
        for yc_format in (17, 49, 57, 0x00010039):
            mu.mem_write(y_arm, raw_y)
            mu.mem_write(uv_arm, raw_uv)
            mu.mem_write(
                0x331FED00,
                struct.pack(
                    "<14I",
                    0x59433531,
                    y_mn103,
                    stride5,
                    w5,
                    h5,
                    yc_format,
                    1,
                    0,
                    0,
                    0,
                    0,
                    0,
                    uv_mn103,
                    stride5,
                ),
            )
            inv_calls.clear()
            cln_calls.clear()
            sleep_calls.clear()
            mu.reg_write(UC_ARM_REG_SP, sp_top - 8)
            mu.mem_write(sp_top - 8, struct.pack("<II", 0x11223344, SENTINEL_THUMB_LR))
            mu.emu_start(0x00007FB0 | 1, SENTINEL_THUMB_LR & ~1)
            self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED00, 4))[0], 0)
            self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED1C, 4))[0], 0x53545231)
            graded_nv_y = bytes(mu.mem_read(y_arm, stride5 * h5))
            graded_nv_uv = bytes(mu.mem_read(uv_arm, stride5 * h5))
            self.assertNotEqual(
                graded_nv_y, raw_y, f"NV16 glitch must modify Y plane (format {yc_format:#x})"
            )
            self.assertNotEqual(
                graded_nv_uv, raw_uv, f"NV16 glitch must modify UV plane (format {yc_format:#x})"
            )
            self.assertIn((y_arm, stride5 * h5), cln_calls)
            self.assertIn((uv_arm, stride5 * h5), cln_calls)

        # 5c. Active Slot 1 (clean, no FX) with Panasonic Photo Style 0 (Standard):
        #     proves active_slot routing AND the 0 ms zero-FX fast path (0 Y/UV cache cleans).
        cfg_clean = bytearray(cfg_bytes)
        cfg_clean[8] = 1  # active_slot = 1 (clean Slot 1)
        struct.pack_into("<I", cfg_clean, 508, zlib.crc32(cfg_clean[:508]) & 0xFFFFFFFF)
        mu.mem_write(0x331FEA00, bytes(cfg_clean))
        mu.reg_write(UC_ARM_REG_R0, 0x331FEA00)
        mu.reg_write(UC_ARM_REG_R1, 512)
        mu.reg_write(UC_ARM_REG_SP, sp_top)
        mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR & ~1)
        mu.emu_start(words[21], SENTINEL_THUMB_LR & ~1)
        self.assertEqual(mu.reg_read(UC_ARM_REG_R0), 0)
        mu.mem_write(y_arm, raw_y)
        mu.mem_write(uv_arm, raw_uv)
        mu.mem_write(
            0x331FED00,
            struct.pack(
                "<14I",
                0x59433531, y_mn103, stride5, w5, h5, 57, 0, 0, 0, 0, 0, 0, uv_mn103, stride5,
            ),
        )
        inv_calls.clear()
        cln_calls.clear()
        sleep_calls.clear()
        mu.reg_write(UC_ARM_REG_SP, sp_top - 8)
        mu.mem_write(sp_top - 8, struct.pack("<II", 0x11223344, SENTINEL_THUMB_LR))
        mu.emu_start(0x00007FB0 | 1, SENTINEL_THUMB_LR & ~1)
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED00, 4))[0], 0)
        self.assertEqual(struct.unpack("<I", mu.mem_read(0x331FED1C, 4))[0], 0x53545231)
        self.assertEqual(bytes(mu.mem_read(y_arm, stride5 * h5)), raw_y)
        self.assertEqual(bytes(mu.mem_read(uv_arm, stride5 * h5)), raw_uv)
        self.assertNotIn((y_arm, stride5 * h5), cln_calls)
        self.assertNotIn((uv_arm, stride5 * h5), cln_calls)


if __name__ == "__main__":
    unittest.main()
