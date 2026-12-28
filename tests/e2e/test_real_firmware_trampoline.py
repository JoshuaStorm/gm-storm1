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
ARENA_BASE = 0x33000000        # Cached ARMv7-A WBWA view of pool10 (L1 desc 0x00015c06)
CALLER_BASE = 0x15000000       # separate RTOS stack and caller-owned buffers
ARENA_SIZE = 0x00100000
ARM_SDRAM_WINDOW_BASE = 0x33100000  # Second 1 MiB of pool10 (0x13100000 + 0x20000000), disjoint from LUT_ARENA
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
        # 1. Convert an MN103 YUV address (0x13180000) via real stock FUN_0000823a -> 0x33180000
        param_addr = CALLER_BASE + 0x90000
        self.mu.mem_write(param_addr, struct.pack("<I", 0x13180000))
        self.mu.reg_write(UC_ARM_REG_SP, CALLER_BASE + ARENA_SIZE - 0x200)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_THUMB_LR)
        self.mu.reg_write(UC_ARM_REG_R0, param_addr)
        self.mu.emu_start(0x0000823A | 1, 0x0000824A)
        arm_yuv_addr = struct.unpack("<I", self.mu.mem_read(param_addr, 4))[0]
        self.assertEqual(arm_yuv_addr, 0x33180000)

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
        stub_end = int(records[0]["stub_end"])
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

        # 2. Stub stock HW IRQ init 0x00005f5e with Thumb `bx lr` (0x4770) and trace its call.
        mu.mem_write(0x00005F5E, struct.pack("<H", 0x4770))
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
            "Stage 0 cold_boot_passthrough must never read or write LUT_ARENA (0x33000000)",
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


if __name__ == "__main__":
    unittest.main()
