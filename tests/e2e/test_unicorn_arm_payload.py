"""Unicorn ARMv7-A CPU emulation tests for compiled `gm1-payload.bin`."""
from __future__ import annotations

import hashlib
from pathlib import Path
import struct
import unittest

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_ARM, UC_HOOK_CODE, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE
from unicorn.arm_const import (
    UC_ARM_REG_C1_C0_2,
    UC_ARM_REG_FPEXC,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R2,
    UC_ARM_REG_R3,
    UC_ARM_REG_SP,
    UC_ARM_REG_LR,
)

ROOT = Path(__file__).resolve().parents[2]
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"

CODE_BASE = 0x002D2000
CODE_SIZE = 0x00070000      # 448 KiB mapped
ARENA_BASE = 0x33100000     # Upper 1 MiB of pool10 in cached ARMv7-A WBWA view (L1 desc 0x00015c06)
CALLER_BASE = 0x15000000  # separate RTOS stack and caller-owned buffers
ARENA_SIZE = 0x00100000     # 1 MiB (.bss only)
OSD_FB_BASE = 0x14000000
OSD_FB_SIZE = 0x00200000    # 2 MiB (720 * 480 * 4 = 1,382,400 bytes)
SENTINEL_LR = 0x0033FFF8

# Simulated caller-owned ISP RAM and YUYV buffers outside the payload arena
MOCK_SHAPER_ADDR = CALLER_BASE + 0x80000     # 3 * 256 * 2 = 1,536 bytes
MOCK_RESIDUAL_ADDR = CALLER_BASE + 0x90000   # 10 * 10 * 10 * 3 * 2 = 6,000 bytes
MOCK_YUYV_ADDR = CALLER_BASE + 0xA0000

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

        # Parse 120-byte DispatchTable at CODE_BASE (30 x u32)
        (
            self.magic,
            self.fn_entry,
            self.fn_clean_dcache,
            self.fn_upload_isp,
            self.fn_on_input,
            self.fn_render_osd,
            self.fn_process_yuv,
            _fn_bench_rebake,
            self.fn_grain,
            _fn_preview10,
            _fn_hook_touch,
            _fn_hook_jpeg,
            self.fn_apply_mode_b17,
            self.fn_apply_halation,
            self.fn_apply_light_leak,
            self.fn_apply_glitch_rack,
            self.fn_apply_retro_dither,
            self._reserved_slot17,
            self._reserved_slot18,
            self.fn_apply_date_stamp,
            self.fn_process_still_frame,
            self.fn_load_config_bytes,
            self.fn_save_config_bytes,
            self.fn_load_lut_file_bytes,
            self._reserved_slot24,
            self.fn_sync_camera_telemetry,
            self.fn_tick_live_view,
            self.fn_render_focus_peaking_osd,
            self.fn_update_histogram_yuyv,
            self.fn_sync_hud_sensors,
        ) = struct.unpack_from("<30I", self.payload, 0)
        self.assertEqual(self.magic, 0x53545231)

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.reg_write(UC_ARM_REG_C1_C0_2, self.mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        self.mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        self.mu.mem_map(CODE_BASE, CODE_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        # Stub Panasonic stock UniPhier L1+L2 invalidate (0x00030ac8), clean-invalidate (0x00030af2),
        # uITRON IRQ nest counter (0x002cf984 = 0), and iwup_tsk (0x0019bf08 = ARM `bx lr`).
        self.mu.mem_map(0x00030000, 0x1000)
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        self.mu.mem_map(0x002CF000, 0x1000)
        self.mu.mem_write(0x002CF984, struct.pack("<I", 0))
        self.mu.mem_map(0x0019B000, 0x1000)
        self.mu.mem_write(0x0019BF08, struct.pack("<I", 0xE12FFF1E))
        self.mu.mem_map(CALLER_BASE, ARENA_SIZE)
        self.mu.mem_map(OSD_FB_BASE, OSD_FB_SIZE)
        self.mu.mem_write(CODE_BASE, self.payload)

    def _call(
        self,
        fn_addr: int,
        r0: int = 0,
        r1: int = 0,
        r2: int = 0,
        r3: int = 0,
        arg4: int = 0,
    ) -> int:
        sp = CALLER_BASE + ARENA_SIZE - 0x100
        self.mu.mem_write(sp, struct.pack("<I", arg4 & 0xFFFFFFFF))
        self.mu.reg_write(UC_ARM_REG_SP, sp)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.reg_write(UC_ARM_REG_R0, r0)
        self.mu.reg_write(UC_ARM_REG_R1, r1)
        self.mu.reg_write(UC_ARM_REG_R2, r2)
        self.mu.reg_write(UC_ARM_REG_R3, r3)
        self.mu.emu_start(fn_addr, SENTINEL_LR)
        return int(self.mu.reg_read(UC_ARM_REG_R0))

    def test_sobel_overlay_matches_scalar(self):
        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold), self.magic)
        for color in (0xFF00F0FF, 0xFFFFAA00, 0xFFFF2828, None):
            self._call(self.fn_on_input, 3, 540, 22)
            for w, h in ((4, 4), (14, 5), (16, 6), (26, 9), (32, 7), (718, 5), (720, 5), (722, 5)):
                with self.subTest(color=color, width=w, height=h):
                    src = hashlib.shake_256(b"sobel").digest(w * h * 2)
                    expected = bytearray(hashlib.shake_256(b"overlay").digest(720 * (h + 1) * 4))
                    self.mu.mem_write(MOCK_YUYV_ADDR, src)
                    self.mu.mem_write(OSD_FB_BASE, bytes(expected))
                    lum = src[::2]
                    hits = 0
                    for y in range(1, h - 1):
                        for x in range(1, min(w, 720) - 1):
                            i = y * w + x
                            a, b, c = lum[i-w-1:i-w+2]
                            d, _, f = lum[i-1:i+2]
                            g, j, k = lum[i+w-1:i+w+2]
                            gx = c + 2*f + k - a - 2*d - g
                            gy = g + 2*j + k - a - 2*b - c
                            if color and abs(gx) + abs(gy) > 165:
                                struct.pack_into("<I", expected, (720*y + x)*4, color)
                                hits += 1
                    actual = self._call(self.fn_render_focus_peaking_osd, MOCK_YUYV_ADDR, OSD_FB_BASE, w, h)
                    self.assertEqual(actual, hits)
                    self.assertEqual(self.mu.mem_read(OSD_FB_BASE, len(expected)), expected)
                    self.assertEqual(self.mu.mem_read(MOCK_YUYV_ADDR, len(src)), src)

    def test_packed_photographic_parity(self):
        import os
        import tempfile
        import subprocess
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"fixtures.bin"
            subprocess.run(["cargo", "test", "-q", "-p", "gm1-lut", "--lib", "packed_arm_reference"],
                           cwd=ROOT, check=True, env=dict(os.environ, GM1_ARM_FIXTURES=str(path)))
            corpus = path.read_bytes()
        size = 96*48*2
        self.assertEqual(len(corpus), 20*size)
        for offset in range(0, len(corpus), size*2):
            src = corpus[offset:offset+size]
            reference = corpus[offset+size:offset+2*size]
            self.mu.mem_write(MOCK_YUYV_ADDR, src)
            self.assertEqual(self._call(self.fn_process_yuv, MOCK_YUYV_ADDR, size), 0)
            actual = self.mu.mem_read(MOCK_YUYV_ADDR, size)
            self.assertEqual(max(abs(a-b) for a,b in zip(actual, reference)), 0, offset//(2*size))

    def test_full_rack_and_editor(self):
        data = MOCK_YUYV_ADDR
        src = bytes((i*73 + i//11) % 256 for i in range(64*32*2))
        for mask in [1 << i for i in range(22)] + [0x3fffff]:
            outputs = []
            for _ in range(2):
                self.mu.mem_write(data, src + b"guard")
                self.assertEqual(self._call(self.fn_apply_glitch_rack, data, 64, 32, mask, 123), 0)
                self.assertEqual(self.mu.mem_read(data+len(src), 5), b"guard")
                outputs.append(bytes(self.mu.mem_read(data, len(src))))
            self.assertEqual(outputs[0], outputs[1])
        for kind, x, y, screen in [(0,8,0,1), (0,4,0,2), (3,500,350,2), (3,620,50,2),
                                   (3,500,260,4), (0,5,0,4), (1,5,0,5), (0,5,0,5)]:
            state = self._call(self.fn_on_input, kind, x, y)
            self.assertEqual((state >> 2) & 7, screen)
            self.assertGreater(self._call(self.fn_render_osd, OSD_FB_BASE), 0)

    def test_imports_and_legacy_dispatch(self):
        rebake, grain, preview, touch, jpeg = struct.unpack_from("<5I", self.payload, 7*4)
        data = 0x34000000
        self.mu.mem_map(data, 65536)
        for fmt in range(3):
            header = b"LUT_3D_SIZE 2\n" if fmt < 2 else b"Mesh 0 12\n"
            white = b"1 1 1\n" if fmt == 0 else b"4095 4095 4095\n"
            source = header + white * 8
            self.mu.mem_write(data, source)
            load = self.fn_load_lut_file_bytes
            self.assertEqual(self._call(load, data, len(source), fmt), 0)
            self.assertEqual(self._call(load, data, len(source)-len(white), fmt), 1)
            self.mu.mem_write(data, b"\x10\x80\x10\x80guard")
            self.assertEqual(self._call(jpeg, data, 4), 0)
            self.assertEqual(bytes(self.mu.mem_read(data, 4)), bytes([255, 128, 255, 128]))
            self.assertEqual(self.mu.mem_read(data+4, 5), b"guard")
        shaper = (b'# 1D channel ramps\nTITLE "RGB"\nDOMAIN_MIN 0 0 0\n'
                  b'DOMAIN_MAX 1 1 1\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n')
        self.mu.mem_write(data, shaper)
        self.assertEqual(self._call(load, data, len(shaper), 0), 0)
        for bad in (b"\xff" * 16, b"LUT_1D_SIZE 4097\n", b"LUT_3D_SIZE 0\n",
                    b"LUT_1D_SIZE 3 extra\n", b"LUT_3D_SIZE 8 extra\n",
                    b"DOMAIN_MIN 0 1 2\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
                    b"DOMAIN_MAX nan 1 1\nLUT_3D_SIZE 2\n", b"LUT_3D_SIZE abc\n",
                    b"LUT_1D_SIZE 2\n0 0 0\n1.0 1.0 extra\n", shaper + b"0 0 0\n",
                    b"LUT_1D_SIZE 2\n0.0 0.0 0.0\n",
                    b"LUT_3D_SIZE\n", b"LUT_3D_SIZE 1\n", b"LUT_3D_SIZE 66\n",
                    b"LUT_1D_SIZE\n", b"LUT_1D_SIZE 1\n",
                    b"TITLE \"only\"\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n",
                    b"DOMAIN_MIN 0 0\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
                    b"DOMAIN_MIN 0 0 0 0\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
                    b"UNKNOWN 1 2 3\n", b"LUT_3D_SIZE 2\n0 0\n",
                    b"LUT_3D_SIZE 2\n0 0 0 0\n", b"LUT_3D_SIZE 2\nnan 0 0\n",
                    b"LUT_3D_SIZE 2\n" + b"0 0 0\n" * 7,
                    b"LUT_3D_SIZE 2\n" + b"0 0 0\n" * 9):
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), 0), 1)
            self.mu.mem_write(data, bytes([35, 128, 180, 128]))
            self.assertEqual(self._call(jpeg, data, 4), 0)
            self.assertEqual(bytes(self.mu.mem_read(data, 4)), bytes([35, 128, 180, 128]))
        valid_cube = b"LUT_3D_SIZE 2\n" + b"0 0 0\n" * 8
        self.mu.mem_write(data, valid_cube)
        self.assertEqual(self._call(load, data, len(valid_cube), 0), 0)
        token_cube = (
            b"TITLE \"TOKENS\"\n\r\n# comment\r\nLUT_3D_SIZE 2\r\n"
            b"+0.5 1e-3 1E+1\n"
            b"0.0 -0.0 0.250000\n"
            b"1.0000000000000000000001 0.999999 2.5e0\n"
            b"1e-20 1e20 0.125\n"
            b".5 0.5 0.5\n"
            b"1 0 0\n"
            b"0 1 0\n"
            b"0 0 1\n"
        )
        self.mu.mem_write(data, token_cube)
        self.assertEqual(self._call(load, data, len(token_cube), 0), 0)
        for bad in (b"LUT_3D_SIZE 999999999999999999999999999999\n",
                    b"LUT_3D_SIZE 2\n1e\n0 0 0\n",
                    b"LUT_3D_SIZE 2\n1e999 0 0\n",
                    b"LUT_3D_SIZE 2\n. 0 0\n",
                    b"LUT_3D_SIZE 2\n+ 0 0\n",
                    b"LUT_3D_SIZE 2\n0. 0 0\n",
                    b"LUT_3D_SIZE 2\n00000000000000000000000000000000000000000000000000000000000001 0 0\n"):
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), 0), 1)
        # Short 34 and 65 headers execute the streaming decimation rows before count rejection.
        for bad in (b"LUT_3D_SIZE 34\n" + b"0.5 0.5 0.5\n" * 10,
                    b"LUT_3D_SIZE 65\n" + b"0.5 0.5 0.5\n" * 10):
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), 0), 1)
        # Overflowing integer tokens in vlt/3dl paths.
        for fmt, bad in [
            (1, b"LUT_3D_SIZE 2\n70000 0 0\n"),
            (1, b"LUT_3D_SIZE 2\n999999999999999999999 0 0\n"),
            (2, b"Mesh 0 12\n70000 0 0\n"),
        ]:
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), fmt), 1)
        self.assertEqual(self._call(load, data, 7, 0), 1)
        self.assertEqual(self._call(load, 0, 16, 0), 1)
        self.assertEqual(self._call(load, data, len(bad), 3), 1)
        # .vlt malformed and edge branches.
        for bad in (b"LUT_3D_SIZE 34\n", b"LUT_3D_SIZE\n", b"LUT_3D_SIZE 2 extra\n",
                    b"LUT_3D_SIZE 2\n0 0\n", b"LUT_3D_SIZE 2\n0 x 0\n",
                    b"LUT_3D_SIZE 2\n0 0 0 0\n", b"LUT_3D_SIZE 2\n" + b"0 0 0\n" * 9):
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), 1), 1)
        # 10-bit .3dl and malformed 3DL branches.
        three_dl = b"Mesh 0 12\n" + b"".join(
            f"{i * 100} {i * 50} {1023 - i}\n".encode() for i in range(8)
        ) * 1
        self.mu.mem_write(data, three_dl)
        self.assertEqual(self._call(load, data, len(three_dl), 2), 0)
        for bad in (b"Mesh 0 12\n0 0\n", b"Mesh 0 12\n0 x 0\n",
                    b"Mesh 0 12\n" + b"1 2 3\n" * 9):
            self.mu.mem_write(data, bad)
            self.assertEqual(self._call(load, data, len(bad), 2), 1)
        # Reserved dispatch slots 17, 18, 24 are zeroed (retired Neural Look / Color Clone hooks).
        self.assertEqual((self._reserved_slot17, self._reserved_slot18, self._reserved_slot24), (0, 0, 0))
        for fn in (preview, rebake):
            self.assertEqual(self._call(fn, MOCK_SHAPER_ADDR, MOCK_RESIDUAL_ADDR, 80, 15), 0)
            self.assertEqual(self._call(fn, 0, 0, 80, 15), 1)
        self.assertEqual(self._call(touch, 200, 400), 1)
        self.assertEqual(self._call(jpeg, data, 3), 1)
        for algo in range(1, 8):
            src = bytes([128])*1024
            self.mu.mem_write(data, src + b"guard")
            self.assertEqual(self._call(grain, data, 32, 16, 0x11010200 | algo), 0)
            self.assertNotEqual(self.mu.mem_read(data, len(src)), src)
            self.assertEqual(self.mu.mem_read(data+len(src), 5), b"guard")

    def test_grain_all_modes_widths_and_color_guards(self) -> None:
        data = MOCK_YUYV_ADDR
        for algo in range(1, 8):
            for size in range(3):
                for strength in (1, 2, 3):
                    for width in (10, 12, 18, 32, 34):
                        height = 5
                        n = width * height * 2
                        src = bytes((i * 17 + algo * 13 + size * 7) % 256 for i in range(n))
                        outputs = []
                        for _ in range(2):
                            self.mu.mem_write(data, src + b"guard")
                            cfg = algo | (strength << 8) | (size << 16) | (0x42 << 24)
                            self.assertEqual(
                                self._call(self.fn_grain, data, width, height, cfg), 0
                            )
                            self.assertEqual(self.mu.mem_read(data + n, 5), b"guard")
                            out = bytes(self.mu.mem_read(data, n))
                            outputs.append(out)
                        self.assertEqual(outputs[0], outputs[1])
                        self.assertNotEqual(outputs[0], src)
                        if algo != 5:  # non-DyeCloud modes preserve U/V bytes exactly
                            self.assertEqual(outputs[0][1::2], src[1::2])

                        # Specular white and pure black remain grain-free (weight == 0).
                        for flat in (bytes([0]) * n, bytes([255]) * n):
                            self.mu.mem_write(data, flat + b"guard")
                            cfg = algo | (strength << 8) | (size << 16) | (0x42 << 24)
                            self.assertEqual(
                                self._call(self.fn_grain, data, width, height, cfg), 0
                            )
                            self.assertEqual(self.mu.mem_read(data, n), flat)
                            self.assertEqual(self.mu.mem_read(data + n, 5), b"guard")

    def test_analog_lab_preview_capture_and_roll(self):
        import zlib
        preview = struct.unpack_from("<I", self.payload, 36*4)[0]
        capture = struct.unpack_from("<I", self.payload, 33*4)[0]
        desc, data, sector = 0x34000000, 0x34001000, CALLER_BASE + 0x200
        self.mu.mem_map(desc, 0x10000)
        self.assertEqual(self._call(self.fn_save_config_bytes, sector, 512), 512)
        cfg = bytearray(self.mu.mem_read(sector, 512))
        # C1 spans bytes 84..95 and 416..433. Select a negative, VHS, shutter
        # driven wavefold, sensor and lens, frame freeze and a 24-shot roll.
        for i, v in [(0, 1), (10, 3), (20, 12), (21, 2), (22, 5), (34, 4),
                     (43, 9), (50, 6), (52, 1), (55, 1)]:
            off = 84 + i//2 if i < 24 else 416 + i//2 - 12
            cfg[off] |= v << (4*(i%2))
        struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
        self.mu.mem_write(sector, bytes(cfg))
        self.assertEqual(self._call(self.fn_load_config_bytes, sector, 512), 0)
        source = bytes([50, 130, 90, 115])*256
        self.mu.mem_write(desc, struct.pack("<5I4sI", data, len(source), 32, 16, 64, b"YUYV", 1))
        self.mu.mem_write(data, source+b"guard")
        # Virtual film-roll counter (bit 10 / 0x400) is retired: capture returns 0x280 (640) and shots stays 0.
        for fn, shots, mask in [(preview, 0, 512), (capture, 0, 640), (preview, 0, 512), (capture, 0, 640)]:
            self.mu.mem_write(data, source)
            stages = self._call(fn, desc)
            self.assertEqual(stages & 0x680, mask)
            self.assertNotEqual(self.mu.mem_read(data, len(source)), source)
            self.assertEqual(self.mu.mem_read(data+len(source), 5), b"guard")
            self.assertEqual(self._call(self.fn_save_config_bytes, sector, 512), 512)
            saved = self.mu.mem_read(sector, 512)
            self.assertEqual(struct.unpack_from("<H", saved, 8)[0], shots)
            self.assertEqual(struct.unpack_from("<I", saved, 508)[0], zlib.crc32(saved[:508]))

        # Hold Display, then cycle the footer. Exercise reduced packed
        # preview above the 180-column cap, preserving ownership guards.
        self._call(self.fn_on_input, 1, 5, 0)
        source = bytes([50,130,90,115])*192*4
        self.mu.mem_write(desc, struct.pack("<5I4sI", data, len(source), 192, 8, 384, b"YUYV", 1))
        for expected in (0, 512, 512):
            self._call(self.fn_on_input, 3, 410, 459)
            self.mu.mem_write(data, source+b"guard")
            self.assertEqual(self._call(preview, desc) & 512, expected)
            self.assertEqual(self.mu.mem_read(data, len(source)) == source, expected == 0)
            self.assertEqual(self.mu.mem_read(data+len(source), 5), b"guard")
            self.assertEqual(self._call(self.fn_save_config_bytes, sector, 512), 512)
            self.assertEqual(struct.unpack_from("<H", self.mu.mem_read(sector, 512), 8)[0], 0)

    def test_cold_start_with_dirty_sdram(self) -> None:
        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.mu.mem_write(ARENA_BASE, b"\xa5" * ARENA_SIZE)
        self.assertEqual(self._call(cold_start), 0x53545231)
        self.assertEqual(self._call(self.fn_save_config_bytes, MOCK_YUYV_ADDR, 512), 512)
        self.assertEqual(bytes(self.mu.mem_read(MOCK_YUYV_ADDR, 4)), b"STM1")
        self.assertEqual(bytes(self.mu.mem_read(ARENA_BASE + ARENA_SIZE - 4, 4)), b"\xa5" * 4)

    def test_camera_transactions(self) -> None:
        import tempfile
        import zlib

        preview = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        cold, live, config, capture = struct.unpack_from("<4I", self.payload, 120)
        self.assertEqual(self._call(cold), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x200000)
        desc, data, overlay = base, base + 0x1000, base + 0x10000
        frame = [data, 64 * 48 * 2, 64, 48, 128, int.from_bytes(b"YUYV", "little"), 1]
        source = bytes([60, 128, 150, 128]) * (64 * 48 // 2)
        self.mu.mem_write(data, source)
        service = CALLER_BASE + 0x100
        self.mu.mem_write(service, bytes.fromhex("1eff2fe1"))  # bx lr
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "STORM1_CFG.BIN"

            def sd(uc, address, size, unused):
                name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 40)).split(b"\0")[0]
                self.assertEqual(name, b"/PRIVATE/LUMIX/LUTS/" + path.name.encode())
                buf, length = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
                if uc.reg_read(UC_ARM_REG_R0):
                    path.write_bytes(bytes(uc.mem_read(buf, length)))
                else:
                    uc.mem_write(buf, path.read_bytes()[:length])
                uc.reg_write(UC_ARM_REG_R0, path.stat().st_size)

            self.mu.hook_add(UC_HOOK_CODE, sd, begin=service, end=service)
            self.assertEqual(self._call(config, service, 1), 0)
            cfg = bytearray(path.read_bytes())
            path.write_bytes(cfg[:100])
            self.assertEqual(self._call(config, service, 0), 1)
            cfg[5] = 0
            cfg[42 + 10] = 1  # software 33
            cfg[42 + 13] = 1  # grain
            path.write_bytes(cfg)
            self.assertEqual(self._call(config, service, 0), 1)
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
            path.write_bytes(cfg)
            self.assertEqual(self._call(config, service, 0), 0)

            tools = struct.unpack_from("<I", self.payload, 37 * 4)[0]
            path = Path(folder) / "STORM1_TOOLS.BIN"
            self.assertEqual(self._call(tools, service, 1), 0)
            sector = bytearray(path.read_bytes())
            self.assertEqual(sector[:5], b"STTL\x01")
            sector[8:13] = bytes.fromhex("5413882231")
            # Master midpoint, shoulder and keyed hue change before ISP fitting.
            sector[14], sector[24], sector[46] = 3, 5, 0xf8
            path.write_bytes(sector)
            self.assertEqual(self._call(tools, service, 0), 1)
            struct.pack_into("<I", sector, 508, zlib.crc32(sector[:508]))
            path.write_bytes(sector)
            self.assertEqual(self._call(tools, service, 0), 0)
            self.assertEqual(self._call(tools, service, 1), 0)
            self.assertEqual(path.read_bytes(), sector)
            sector[13:48] = bytes(35)
            sector[58:63] = bytes.fromhex("2143658732")
            sector[63:83] = bytes.fromhex("5465568581261234783202492321125645321512")
            sector[83:92] = bytes.fromhex("111243309111010003")
            sector[48] = 0x23  # horizontal gradient
            sector[53] = 0x42  # radial exposure and clarity
            sector[54] = 0x45  # dehaze and diffusion
            struct.pack_into("<I", sector, 508, zlib.crc32(sector[:508]))
            path.write_bytes(sector)
            self.assertEqual(self._call(tools, service, 0), 0)

        save, restore = struct.unpack_from("<2I", self.payload, 34 * 4)
        # Bind an editable source to the exact configuration loaded above.
        body = b"Q33\x01" + bytes(cfg[-4:]) + bytes(33**3 * 6)
        editable = body + struct.pack("<I", zlib.crc32(body))
        reader = service + 0x200
        self.mu.mem_write(reader, bytes.fromhex("1eff2fe1"))

        def read_pair(uc, address, size, unused):
            name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 48)).split(b"\0")[0]
            files = {b"/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN": bytes(cfg),
                     b"/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C1.q12": editable}
            content = files[name]
            self.assertEqual(uc.reg_read(UC_ARM_REG_R3), len(content))
            uc.mem_write(uc.reg_read(UC_ARM_REG_R2), content)
            uc.reg_write(UC_ARM_REG_R0, len(content))

        self.mu.hook_add(UC_HOOK_CODE, read_pair, begin=reader, end=reader)
        self.assertEqual(self._call(restore, reader, base + 0x180000, len(editable)), 0)
        editable = editable[:-1] + bytes([editable[-1] ^ 1])
        self.assertEqual(self._call(restore, reader, base + 0x180000, len(editable)), 1)
        self.assertEqual(self._call(config, 0, 1), 0xffffffff)
        self.assertEqual(self._call(save, service, 0, ARENA_BASE, 33**3*12 + 12), 0xffffffff)
        operations = []
        driver = service + 0x100
        self.mu.mem_write(driver, bytes.fromhex("1eff2fe1"))

        def short_write(uc, address, size, unused):
            op = uc.reg_read(UC_ARM_REG_R0)
            operations.append(op)
            if op == 1:
                block = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R2), 512))
                self.assertTrue(block.startswith(b'TITLE "CUSTOM_C1"'))
                self.assertIn(b"LUT_3D_SIZE 33", block)
            uc.reg_write(UC_ARM_REG_R0, 511 if op == 1 else 0)

        self.mu.hook_add(UC_HOOK_CODE, short_write, begin=driver, end=driver)
        self.assertEqual(self._call(save, driver, 0, base + 0x180000, 33**3*12 + 12), 1)
        self.assertEqual(operations, [0, 1, 4])

        def refresh(event, key, plane=overlay, y=0):
            values = frame + [plane, 720*480*4, 250, 800, 0, 80, 120, -5, event, key, y]
            self.mu.mem_write(desc, struct.pack("<18i", *values))
            return self._call(live, desc)

        self.assertEqual(refresh(0, 8, data), 0xffffffff)
        self.assertEqual(refresh(1, 5) >> 2 & 7, 5)
        self.assertEqual(refresh(3, 575, y=459) >> 2 & 7, 6)
        self.assertEqual(refresh(3, 390, y=55) >> 2 & 7, 6)
        self.assertEqual(bytes(self.mu.mem_read(data, len(source))), source)
        self.assertEqual(refresh(3, 650, y=459) >> 2 & 7, 6)
        self.assertEqual(refresh(3, 390, y=18) >> 2 & 7, 5)
        self.assertEqual(refresh(3, 390, y=18) >> 2 & 7, 0)
        self.assertEqual(refresh(0, 8) >> 2 & 7, 1)
        self.assertTrue(any(self.mu.mem_read(overlay, 720*480*4)))
        self.assertEqual(refresh(0, 4) >> 2 & 7, 2)
        self.assertEqual(refresh(3, 540, y=20) >> 8 & 255, 5)
        self.assertEqual(self._call(self.fn_save_config_bytes, desc, 512), 512)
        # Neural Look / Color Clone is retired; slot name remains its default recipe name.
        self.assertEqual(bytes(self.mu.mem_read(desc + 18, 10)), b"KODAK_2383")
        self.assertEqual(bytes(self.mu.mem_read(data, len(source))), source)
        for i, bad in [(0, 0x33080000), (1, len(source)-1), (4, 130), (5, 0), (6, 0)]:
            invalid = frame.copy()
            invalid[i] = bad
            self.mu.mem_write(desc, struct.pack("<7I", *invalid))
            self.assertEqual(self._call(capture, desc), 0xffffffff)
            self.assertEqual(self._call(preview, desc), 0xffffffff)
        self.assertEqual(refresh(1, 7) & 1, 1)
        self.assertEqual(self._call(capture, desc), 0)
        self.assertEqual(bytes(self.mu.mem_read(data, len(source))), source)
        self.assertEqual(refresh(1, 7) & 1, 0)
        audio, bracket, metadata, snap = struct.unpack_from("<4I", self.payload, 38 * 4)
        out_desc, out, table = base+0x200, base+0x5000, base+0x400
        self.mu.mem_write(out_desc, struct.pack("<7I", out, *frame[1:]))
        self.assertEqual(self._call(bracket, desc, desc, 0), 0xffffffff)
        self.assertEqual(self._call(bracket, desc, out_desc, 3), 0xffffffff)
        renders = []
        for idx in range(3):
            self.assertEqual(self._call(bracket, desc, out_desc, idx), len(source))
            renders.append(bytes(self.mu.mem_read(out, len(source))))
        self.assertEqual(len(set(renders)), 3)
        self.assertEqual(bytes(self.mu.mem_read(data, len(source))), source)
        self.assertEqual(self._call(snap, 0, 6), 0xffffffff)
        self.mu.mem_write(table, struct.pack("<6H", 90, 80, 70, 60, 50, 40))
        self.assertEqual(self._call(snap, table, 6), 70)
        self.assertEqual(self._call(metadata, out, 1044), 0)
        self.assertEqual(self._call(audio, 256), 0xffffffff)
        self.assertEqual(self._call(audio, 112), 0)
        # ModeB is capture-only: live preview never reports the software 33^3 stage bit 2.
        self.assertEqual(self._call(preview, desc) & 0x1020, 0x1020)
        self.assertEqual(self._call(preview, desc) & 4, 0)
        self.assertEqual(self._call(preview, desc) & 0x1000, 0x1000)
        self.assertNotEqual(bytes(self.mu.mem_read(data, len(source))), source)
        self.mu.mem_write(data, source)
        stages = self._call(capture, desc)
        self.assertEqual(stages & 0x24, 0x24)
        self.assertEqual(stages & 2048, 2048)
        self.assertEqual(stages & 4096, 4096)
        # Virtual film-roll shooting lock (bit 13 = 8192 / 0xfffffffc) is retired.
        self.assertEqual(stages & 8192, 0)
        self.assertLess(stages & ~14336, 512)
        self.assertEqual(self._call(metadata, out, 1043), 0xffffffff)
        self.assertEqual(self._call(metadata, out, 1044), 1044)
        meta = self.mu.mem_read(out, 1044)
        self.assertEqual(meta[:4], b"GM1S")
        self.assertEqual(meta[528:532], b"STTL")
        self.assertEqual(zlib.crc32(meta[:1040]), struct.unpack_from("<I",meta,1040)[0])
        self.assertNotEqual(self._call(capture, desc), 0xfffffffc)
        self.assertNotEqual(bytes(self.mu.mem_read(data, len(source))), source)

    def test_cross_frame_roll_sequence_replay(self) -> None:
        import zlib
        from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3

        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        capture = struct.unpack_from("<I", self.payload, 33 * 4)[0]
        preview = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        tools_io = struct.unpack_from("<I", self.payload, 37 * 4)[0]
        metadata = struct.unpack_from("<I", self.payload, 40 * 4)[0]
        self.assertEqual(self._call(cold), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x400000)
        config_ptr = base + 0x100
        service = base + 0x1000
        desc = base + 0x2000
        data = base + 0x10000
        snap = base + 0x80
        meta_out = base + 0x20000
        self.mu.mem_write(service, bytes.fromhex("1eff2fe1"))
        files = {}

        def set_nibble(buf, byte, high, value):
            shift = 4 if high else 0
            buf[byte] = (buf[byte] & ~(0xF << shift)) | ((value & 0xF) << shift)

        def set_lab(buf, slot, setting, value):
            if setting < 24:
                byte = 16 + 80 * slot + 68 + setting // 2
            else:
                byte = 416 + 18 * slot + (setting - 24) // 2
            set_nibble(buf, byte, setting % 2 == 1, value)

        def set_studio(buf, slot, setting, value):
            set_nibble(buf, 8 + slot * 90 + setting // 2, setting % 2 == 1, value)

        def fix_crc(buf):
            struct.pack_into("<I", buf, 508, zlib.crc32(buf[:508]))

        def service_hook(uc, address, size, unused):
            write = uc.reg_read(UC_ARM_REG_R0)
            name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 64)).split(b"\0")[0]
            key = "tools" if name.endswith(b"STORM1_TOOLS.BIN") else "config" if name.endswith(b"STORM1_CFG.BIN") else None
            ptr, n = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            if write:
                if key:
                    files[key] = bytes(uc.mem_read(ptr, n))
                    uc.reg_write(UC_ARM_REG_R0, n)
                else:
                    uc.reg_write(UC_ARM_REG_R0, 0)
                return
            content = files.get(key, b"")
            uc.mem_write(ptr, content[:n])
            uc.reg_write(UC_ARM_REG_R0, len(content))

        self.mu.hook_add(UC_HOOK_CODE, service_hook, begin=service, end=service)
        self.assertEqual(self._call(self.fn_save_config_bytes, config_ptr, 512), 512)
        cfg = bytearray(self.mu.mem_read(config_ptr, 512))
        self.assertEqual(self._call(tools_io, service, 1), 0)
        tools = bytearray(files["tools"])
        for slot in (0, 1):
            set_lab(cfg, slot, 50, 1)
            set_lab(cfg, slot, 51, 8)
            set_lab(cfg, slot, 52, 1)
        cfg[5] = 0
        fix_crc(cfg)
        for setting, value in [(159, 1), (160, 1), (161, 1), (162, 0), (170, 0), (171, 0), (172, 0), (173, 0)]:
            set_studio(tools, 0, setting, value)
        fix_crc(tools)
        files["config"], files["tools"] = bytes(cfg), bytes(tools)
        self.mu.mem_write(config_ptr, files["config"])
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)
        self.assertEqual(self._call(tools_io, service, 0), 0)

        def cfg_now():
            self.assertEqual(self._call(self.fn_save_config_bytes, snap, 512), 512)
            return bytes(self.mu.mem_read(snap, 512))

        def tools_now():
            self.assertEqual(self._call(tools_io, service, 1), 0)
            return bytes(files["tools"])

        def reload_tools(mutator=None):
            buf = bytearray(files["tools"])
            if mutator:
                mutator(buf)
            fix_crc(buf)
            files["tools"] = bytes(buf)
            self.assertEqual(self._call(tools_io, service, 0), 0)

        def used_and_lock():
            buf = tools_now()
            used = (buf[8 + 85] & 15) + 16 * ((buf[8 + 85] >> 4) & 15)
            lock = buf[8 + 86] & 15
            generation = (buf[8 + 86] >> 4) & 15
            return used, lock, generation

        def frame(w, h, offset):
            stride = w * 2
            size = stride * h
            src = bytes(((i * 37 + i // 11 + offset) % 256) for i in range(size))
            self.mu.mem_write(data, src + b"guard")
            self.mu.mem_write(
                desc,
                struct.pack("<7I", data, size, w, h, stride, int.from_bytes(b"YUYV", "little"), 1),
            )
            return src, size

        transactional = struct.unpack_from("<I", self.payload, 42 * 4)[0]
        sink = base + 0x4000
        self.mu.mem_write(sink, bytes.fromhex("1eff2fe1"))
        snapshots = []
        outcome = 0

        def publish(uc, address, size, unused):
            self.assertEqual(uc.reg_read(UC_ARM_REG_R0), 8 if outcome == 1 else 7)
            self.assertEqual(uc.reg_read(UC_ARM_REG_R1), data)
            self.assertEqual(uc.reg_read(UC_ARM_REG_R2), 64 * 32 * 2)
            snapshots.append(bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R3), 1044)))
            uc.reg_write(UC_ARM_REG_R0, outcome)

        self.mu.hook_add(UC_HOOK_CODE, publish, begin=sink, end=sink)
        frame(64, 32, 1)
        before = cfg_now(), tools_now()
        self.assertEqual(self._call(transactional, desc, 7, 0), 0xFFFFFFFF)
        self.assertEqual(self._call(transactional, desc, 7, sink), 0xFFFFFFFD)
        self.assertEqual((cfg_now(), tools_now()), before)
        self.assertEqual(self._call(metadata, meta_out, 1044), 0)
        outcome = 2
        frame(64, 32, 1)
        stages = self._call(transactional, desc, 7, sink)
        self.assertLess(stages, 1 << 16)
        self.assertEqual(stages & 0xC000, 0xC000)
        self.assertEqual(len(snapshots), 2)
        self.assertEqual(snapshots[0], snapshots[1])
        self.assertEqual(self._call(transactional, desc, 7, sink), 0xFFFFFFFF)
        self.assertEqual(len(snapshots), 2)
        # Virtual film-roll shooting locks & roll counters are retired: bit 10/13 clear, shutter unblocked.
        self.assertEqual(stages & (1 << 10), 0)
        self.assertEqual(struct.unpack_from("<H", cfg_now(), 8)[0], 0)
        self.assertEqual(used_and_lock()[:2], (0, 0))

        # Transactional capture with partial bracket outcome=1 succeeds freely without roll locks.
        frame(64, 32, 3)
        outcome = 1
        self.assertEqual(self._call(transactional, desc, 7, sink), 0xFFFFFFFF)
        saved = self._call(transactional, desc, 8, sink)
        self.assertLess(saved, 1 << 16)
        self.assertEqual(saved & 0xC000, 0x4000)
        self.assertEqual(len(snapshots), 3)
        self.assertEqual(struct.unpack_from("<H", cfg_now(), 8)[0], 0)
        self.assertEqual(used_and_lock()[:2], (0, 0))

        # Repeated captures never hit virtual film-roll BLOCKED (0xFFFFFFFC).
        for step in range(3, 8):
            frame(64, 32, step)
            self.assertNotIn(self._call(capture, desc), (0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFC))

        # Disable transport roll length so temporal history keys can be isolated.
        cfg = bytearray(files["config"])
        set_lab(cfg, 0, 52, 0)
        set_lab(cfg, 1, 52, 0)
        cfg[5] = 0
        fix_crc(cfg)
        files["config"] = bytes(cfg)
        self.mu.mem_write(config_ptr, files["config"])
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)

        def preview_frame_bytes(w, h, offset):
            src, size = frame(w, h, offset)
            rc = self._call(preview, desc)
            self.assertNotIn(rc, (0xFFFFFFFE, 0xFFFFFFFF))
            return bytes(self.mu.mem_read(data, size))

        p0 = preview_frame_bytes(64, 32, 5)
        p1 = preview_frame_bytes(64, 32, 5)
        self.assertNotEqual(p0, p1)
        s0 = preview_frame_bytes(96, 48, 5)
        s1 = preview_frame_bytes(96, 48, 5)
        self.assertNotEqual(s0, s1)
        self.assertEqual(preview_frame_bytes(64, 32, 5), p0)
        cfg = bytearray(files["config"])
        cfg[5] = 1
        fix_crc(cfg)
        files["config"] = bytes(cfg)
        self.mu.mem_write(config_ptr, files["config"])
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)
        q0 = preview_frame_bytes(64, 32, 5)
        self.assertEqual(q0, p0)
        self.assertNotEqual(preview_frame_bytes(64, 32, 5), q0)

        # Metadata snapshot binds the pre-capture config and Studio sectors.
        cfg = bytearray(files["config"])
        cfg[5] = 0
        fix_crc(cfg)
        files["config"] = bytes(cfg)
        self.mu.mem_write(config_ptr, files["config"])
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)
        reload_tools(lambda b: (set_studio(b, 0, 170, 0), set_studio(b, 0, 171, 0), set_studio(b, 0, 172, 0), set_studio(b, 0, 159, 1)))
        cfg_before, tools_before = cfg_now(), tools_now()
        frame(64, 32, 11)
        self.assertNotIn(self._call(capture, desc), (0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFC))
        self.assertEqual(self._call(metadata, meta_out, 1044), 1044)
        meta = bytes(self.mu.mem_read(meta_out, 1044))
        self.assertEqual(meta[:4], b"GM1S")
        self.assertEqual(zlib.crc32(meta[:1040]), struct.unpack_from("<I", meta, 1040)[0])
        self.assertEqual(meta[16:528], cfg_before)
        self.assertEqual(meta[528:1040], tools_before)

    def test_signal_fixed_point_arm_replay(self) -> None:
        import os
        import subprocess
        import tempfile
        from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "signal_fixtures.bin"
            subprocess.run(
                ["cargo", "test", "-q", "-p", "gm1-firmware", "--lib", "signal_fixed_point_arm_fixture"],
                cwd=ROOT,
                check=True,
                env=dict(os.environ, GM1_SIGNAL_FIXTURES=str(path)),
            )
            blob = path.read_bytes()
        config = blob[:512]
        tools = blob[512:1024]
        off = 1024
        frames = []
        for _ in range(2):
            length = struct.unpack_from("<I", blob, off)[0]
            off += 4
            source = blob[off:off + length]
            off += length
            expected = blob[off:off + length]
            off += length
            frames.append((source, expected))
        self.assertEqual(off, len(blob))

        self.assertEqual(self._call(self.fn_entry), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x200000)
        config_ptr, service, desc, data = base + 0x100, base + 0x1000, base + 0x2000, base + 0x10000
        self.mu.mem_write(service, bytes.fromhex("1eff2fe1"))

        def service_hook(uc, address, size, unused):
            name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 64)).split(b"\0")[0]
            ptr, n = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            if uc.reg_read(UC_ARM_REG_R0):
                uc.reg_write(UC_ARM_REG_R0, 0)
                return
            content = tools if name.endswith(b"STORM1_TOOLS.BIN") else config if name.endswith(b"STORM1_CFG.BIN") else b""
            uc.mem_write(ptr, content[:n])
            uc.reg_write(UC_ARM_REG_R0, len(content))

        self.mu.hook_add(UC_HOOK_CODE, service_hook, begin=service, end=service)
        tools_io = struct.unpack_from("<I", self.payload, 37 * 4)[0]
        preview = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        self.mu.mem_write(config_ptr, config)
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)
        self.assertEqual(self._call(tools_io, service, 0), 0)
        for source, expected in frames:
            self.mu.mem_write(data, source + b"guard")
            self.mu.mem_write(
                desc,
                struct.pack("<7I", data, len(source), 96, 48, 192, int.from_bytes(b"YUYV", "little"), 1),
            )
            rc = self._call(preview, desc)
            self.assertNotEqual(rc, 0xFFFFFFFE)
            self.assertNotEqual(rc, 0xFFFFFFFF)
            self.assertEqual(bytes(self.mu.mem_read(data, len(source))), expected)
            self.assertEqual(self.mu.mem_read(data + len(source), 5), b"guard")

    def test_memory_boundary_guards(self) -> None:
        import struct
        from unicorn.arm_const import UC_ARM_REG_R1

        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        preview = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        live = struct.unpack_from("<I", self.payload, 31 * 4)[0]
        self.assertEqual(self._call(cold), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x200000)
        exact = 0x3FFFF000
        self.mu.mem_map(exact, 0x1000)
        desc = base + 0x100
        source = bytes((i * 29 + i // 7) % 256 for i in range(64 * 32 * 2))
        self.mu.mem_write(exact, source)
        yuyv = int.from_bytes(b"YUYV", "little")
        frame = [exact, len(source), 64, 32, 128, yuyv, 1]
        self.mu.mem_write(desc, struct.pack("<7I", *frame))
        rc = self._call(preview, desc)
        self.assertNotIn(rc, (0xFFFFFFFE, 0xFFFFFFFF))

        # Exact end + 1 byte over the 32-bit window must be rejected without reading.
        self.mu.mem_write(desc, struct.pack("<7I", exact + 1, *frame[1:]))
        self.assertEqual(self._call(preview, desc), 0xFFFFFFFF)
        # Misaligned descriptor pointer.
        self.mu.mem_write(desc, struct.pack("<7I", *frame))
        self.assertEqual(self._call(preview, desc + 1), 0xFFFFFFFF)
        # Descriptor overlapping the frame buffer.
        data = base + 0x1000
        self.mu.mem_write(data, source)
        self.mu.mem_write(data, struct.pack("<7I", data, *frame[1:]))
        self.assertEqual(self._call(preview, data), 0xFFFFFFFF)
        # Invalid ownership/format/geometry/stride combinations.
        bad_frames = [
            [data, len(source), 64, 32, 128, yuyv, 2],
            [data, len(source), 64, 32, 128, 0, 1],
            [data, len(source), 63, 32, 128, yuyv, 1],
            [data, len(source), 64, 32, 132, yuyv, 1],
            [data, len(source) - 4, 64, 32, 128, yuyv, 1],
            [data, len(source), 8194, 32, 16388, yuyv, 1],
        ]
        for bad in bad_frames:
            self.mu.mem_write(desc, struct.pack("<7I", *bad))
            self.assertEqual(self._call(preview, desc), 0xFFFFFFFF)
        # Frame buffer inside the reserved arena/code cave is external-invalid.
        arena_frame = [0x13000000, len(source), 64, 32, 128, yuyv, 1]
        self.mu.mem_write(desc, struct.pack("<7I", *arena_frame))
        self.assertEqual(self._call(preview, desc), 0xFFFFFFFF)

        # Live overlay overlap and alignment guards.
        overlay = base + 0x40000
        osd_bytes = 720 * 480 * 4
        values = [data, len(source), 64, 32, 128, yuyv, 1,
                  overlay, osd_bytes, 250, 800, 0, 80, 120, 0, -1, 0, 0]
        self.mu.mem_write(desc, struct.pack("<18i", *values))
        rc = self._call(live, desc)
        self.assertNotIn(rc, (0xFFFFFFFE, 0xFFFFFFFF))
        for idx, bad in [(7, data), (7, overlay + 2), (1, overlay)]:
            test = values.copy()
            test[idx] = bad
            if idx == 1:
                test[0] = overlay
            self.mu.mem_write(desc, struct.pack("<18i", *test))
            self.assertEqual(self._call(live, desc), 0xFFFFFFFF)
        self.assertEqual(self._call(live, desc + 1), 0xFFFFFFFF)

    def test_grade_pipeline_arm_parity(self) -> None:
        import os
        import subprocess
        import tempfile
        from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "grade_fixtures.bin"
            subprocess.run(
                ["cargo", "test", "-q", "-p", "gm1-firmware", "--lib", "grade_pipeline_arm_fixture"],
                cwd=ROOT,
                check=True,
                env=dict(os.environ, GM1_GRADE_FIXTURES=str(path)),
            )
            blob = path.read_bytes()
        off = 0
        cube_len = struct.unpack_from("<I", blob, off)[0]
        off += 4
        cube = blob[off:off + cube_len]
        off += cube_len
        config = blob[off:off + 512]
        off += 512
        tools = blob[off:off + 512]
        off += 512
        input_len = struct.unpack_from("<I", blob, off)[0]
        off += 4
        source = blob[off:off + input_len]
        expected = blob[off + input_len:off + 2 * input_len]
        self.assertEqual(len(expected), input_len)

        self.assertEqual(self._call(self.fn_entry), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x200000)
        config_ptr, service, cube_ptr = base + 0x100, base + 0x1000, base + 0x2000
        desc, data = base + 0x3000, base + 0x10000
        self.mu.mem_write(service, bytes.fromhex("1eff2fe1"))

        def service_hook(uc, address, size, unused):
            write = uc.reg_read(UC_ARM_REG_R0)
            name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 64)).split(b"\0")[0]
            ptr, n = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            if write:
                uc.reg_write(UC_ARM_REG_R0, 0)
                return
            content = tools if name.endswith(b"STORM1_TOOLS.BIN") else config if name.endswith(b"STORM1_CFG.BIN") else b""
            uc.mem_write(ptr, content[:n])
            uc.reg_write(UC_ARM_REG_R0, len(content))

        self.mu.hook_add(UC_HOOK_CODE, service_hook, begin=service, end=service)
        tools_io = struct.unpack_from("<I", self.payload, 37 * 4)[0]
        preview = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        self.mu.mem_write(config_ptr, config)
        self.assertEqual(self._call(self.fn_load_config_bytes, config_ptr, 512), 0)
        self.assertEqual(self._call(tools_io, service, 0), 0)
        self.mu.mem_write(cube_ptr, cube)
        self.assertEqual(self._call(self.fn_load_lut_file_bytes, cube_ptr, len(cube), 0), 0)
        self.mu.mem_write(data, source + b"guard")
        self.mu.mem_write(
            desc,
            struct.pack("<7I", data, input_len, 96, 48, 192, int.from_bytes(b"YUYV", "little"), 1),
        )
        capture = struct.unpack_from("<I", self.payload, 33 * 4)[0]
        rc = self._call(capture, desc)
        self.assertNotEqual(rc, 0xFFFFFFFE)
        self.assertNotEqual(rc, 0xFFFFFFFF)
        self.assertEqual(bytes(self.mu.mem_read(data, input_len)), expected)
        self.assertEqual(self.mu.mem_read(data + input_len, 5), b"guard")

    def test_camera_bound_look_transaction_v2(self) -> None:
        import zlib

        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        save, restore = struct.unpack_from("<2I", self.payload, 34 * 4)
        tools = struct.unpack_from("<I", self.payload, 37 * 4)[0]
        self.assertEqual(self._call(cold), 0x53545231)
        base = 0x34000000
        self.mu.mem_map(base, 0x200000)
        scratch = base + 0x180000
        snapshot = base + 0x10000
        driver = base + 0x100
        reader = base + 0x200
        self.mu.mem_write(driver, bytes.fromhex("1eff2fe1"))
        self.mu.mem_write(reader, bytes.fromhex("1eff2fe1"))
        disk = {}
        staged = {}
        operations = []

        def driver_hook(uc, address, size, unused):
            op = uc.reg_read(UC_ARM_REG_R0)
            operations.append(op)
            ptr, n = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            if op == 0:
                staged.clear()
            elif op == 1:
                staged["cube"] = staged.get("cube", b"") + bytes(uc.mem_read(ptr, n))
            elif op in (2, 5, 6):
                staged[op] = bytes(uc.mem_read(ptr, n))
            elif op == 3:
                disk["cube"] = staged["cube"]
                disk["config"] = staged[2]
                disk["base"] = staged[5]
                disk["tools"] = staged[6]
            elif op == 4:
                staged.clear()
            uc.reg_write(UC_ARM_REG_R0, n if op in (1, 2, 5, 6) else 0)

        def reader_hook(uc, address, size, unused):
            write = uc.reg_read(UC_ARM_REG_R0)
            name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 48)).split(b"\0")[0]
            ptr, n = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            key = {b"/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN": "config",
                   b"/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN": "tools",
                   b"/PRIVATE/LUMIX/LUTS/CUSTOM/CUSTOM_C1.q12": "base"}.get(name)
            if write:
                if key == "tools":
                    disk["tools"] = bytes(uc.mem_read(ptr, min(n, 512)))
                    uc.reg_write(UC_ARM_REG_R0, 512)
                else:
                    uc.reg_write(UC_ARM_REG_R0, 0)
                return
            data = disk.get(key) if key else None
            if data is None:
                uc.reg_write(UC_ARM_REG_R0, 0)
                return
            uc.mem_write(ptr, data[:n])
            uc.reg_write(UC_ARM_REG_R0, len(data))

        self.mu.hook_add(UC_HOOK_CODE, driver_hook, begin=driver, end=driver)
        self.mu.hook_add(UC_HOOK_CODE, reader_hook, begin=reader, end=reader)
        self.assertEqual(self._call(save, driver, 0, scratch, 33**3 * 12 + 12), 0)
        self.assertEqual(operations[0], 0)
        self.assertEqual(operations[-1], 3)
        self.assertIn(6, operations)
        self.assertEqual(disk["base"][:4], b"Q33\x02")
        self.assertEqual(len(disk["base"]), 33**3 * 6 + 12)
        self.assertTrue(disk["cube"].startswith(b'TITLE "CUSTOM_C1"'))
        self.assertEqual(disk["tools"][:5], b"STTL\x01")
        self.assertEqual(struct.unpack_from("<I", disk["tools"], 508)[0], zlib.crc32(disk["tools"][:508]))
        self.assertEqual(struct.unpack_from("<I", disk["config"], 508)[0], zlib.crc32(disk["config"][:508]))

        # Bound save restores in both mount orders.
        self.assertEqual(self._call(restore, reader, scratch, len(disk["base"])), 0)
        self.assertEqual(self._call(tools, reader, 0), 0)
        self.assertEqual(self._call(tools, reader, 0), 0)
        self.assertEqual(self._call(restore, reader, scratch, len(disk["base"])), 0)
        self.assertEqual(struct.unpack_from("<H", disk["config"], 8)[0], 0)
        self.assertEqual(self._call(self.fn_save_config_bytes, snapshot, 512), 512)
        self.assertEqual(bytes(self.mu.mem_read(snapshot, 512)), disk["config"])

        # Valid CRC replacement of a grade nibble fails the bound look digest.
        tampered = bytearray(disk["tools"])
        tampered[8 + 17] ^= 0x10
        struct.pack_into("<I", tampered, 508, zlib.crc32(tampered[:508]))
        good_tools = disk["tools"]
        disk["tools"] = bytes(tampered)
        self.assertEqual(self._call(restore, reader, scratch, len(disk["base"])), 1)

        # Mutable roll state remains outside the digest and still restores.
        rolled = bytearray(good_tools)
        rolled[8 + 85] = 0x2D
        rolled[8 + 86] = 0x91
        struct.pack_into("<I", rolled, 508, zlib.crc32(rolled[:508]))
        cfg = bytearray(disk["config"])
        struct.pack_into("<H", cfg, 8, 123)
        struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
        disk["tools"] = bytes(rolled)
        disk["config"] = bytes(cfg)
        self.assertEqual(self._call(restore, reader, scratch, len(disk["base"])), 0)
        self.assertEqual(self._call(self.fn_save_config_bytes, snapshot, 512), 512)
        # Reserved roll_shot bytes (offset 8..10) encode as 0 after film-roll retirement.
        self.assertEqual(struct.unpack_from("<H", self.mu.mem_read(snapshot, 512), 8)[0], 0)
        self.assertEqual(self._call(tools, reader, 1), 0)

    def test_entry_returns_magic(self) -> None:
        self.assertEqual(self._call(self.fn_entry), 0x53545231)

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
        self._call(self.fn_clean_dcache, ARENA_BASE, 128)  # 4 cache lines (32B each)

        self.assertEqual(dccmvac_count, 4)
        self.assertTrue(dsb_seen)
        self.assertTrue(isb_seen)
        for address, length in [(1, 0), (31, 2), (32, 129), (0xffffff80, 127)]:
            dccmvac_count = 0
            self._call(self.fn_clean_dcache, address, length)
            expected = ((address % 32 + length + 31) // 32) if length else 0
            self.assertEqual(dccmvac_count, expected)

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
        rc = self._call(self.fn_upload_isp, MOCK_SHAPER_ADDR, MOCK_RESIDUAL_ADDR)
        self.assertEqual(rc, 0)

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

    def test_full_e2e_arm_ui_osd_render_fallback_and_yuv_capture(self) -> None:
        # 1. Boot GM-STORM1 runtime on ARMv7-A
        self.assertEqual(self._call(self.fn_entry), 0x53545231)

        # 2. Render LiveViewHud into 720x480 ARGB8888 OSD buffer
        drawn_hud = self._call(self.fn_render_osd, OSD_FB_BASE)
        self.assertGreater(drawn_hud, 50_000)

        # 3. Select ISO with two right presses (Shutter -> Aperture -> ISO), then raise it two steps with up.
        self._call(self.fn_on_input, 0, 3, 0)
        self._call(self.fn_on_input, 0, 3, 0)
        self._call(self.fn_on_input, 0, 0, 0)
        state = self._call(self.fn_on_input, 0, 0, 0)
        iso = (state >> 16) & 0xFFFF
        self.assertEqual(iso, 800)

        # 4. Open Quick Menu (ButtonPress Fn2QMenu=8) -> active_screen == 1
        state_q = self._call(self.fn_on_input, 0, 8, 0)
        self.assertEqual((state_q >> 2) & 0x3, 1)

        # 5. Hold Fn1 (event_kind=1, btn=7) -> StockFallbackMode -> 0 OSD pixels drawn
        state_fb = self._call(self.fn_on_input, 1, 7, 0)
        self.assertEqual(state_fb & 0x3, 1)          # StockFallbackMode
        self.assertEqual((state_fb >> 8) & 0xFF, 1)  # SetStockOsdSuppressed(false)
        drawn_fb = self._call(self.fn_render_osd, OSD_FB_BASE)
        self.assertEqual(drawn_fb, 0)

        # 6. Pre-JPEG YUYV capture via ModeB_SoftwareNeon on ARMv7-A
        yuyv_in = bytes([64, 128, 200, 128, 120, 110, 180, 140])
        self.mu.mem_write(MOCK_YUYV_ADDR, yuyv_in)
        rc = self._call(self.fn_process_yuv, MOCK_YUYV_ADDR, len(yuyv_in))
        self.assertEqual(rc, 0)
        yuyv_out = bytes(self.mu.mem_read(MOCK_YUYV_ADDR, len(yuyv_in)))
        # Identity LUT preserves luma ordering (y1 > y0)
        self.assertGreater(yuyv_out[2], yuyv_out[0])


    def test_halation_720x480_direct_path_kernel_coverage(self) -> None:
        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold), self.magic)
        w, h = 720, 480
        nbytes = w * h * 2
        buf_addr = 0x36000000
        self.mu.mem_map(buf_addr, 0x100000)
        source = bytes([(i * 29) & 0xFF for i in range(nbytes)])
        self.mu.mem_write(buf_addr, source)
        self.assertEqual(self._call(self.fn_apply_halation, buf_addr, w, h, 2, 0), 0)
        out = bytes(self.mu.mem_read(buf_addr, nbytes))
        self.assertNotEqual(out, source)
        self.assertEqual(
            hashlib.sha256(out).hexdigest(),
            "1410da1cb4f82fe03daa181d7e42d63aceb8ca1f1d669b0b84a0bccb364ac039",
        )

    def test_stage6_hud_live_level_sensor_and_disp_density_cycle(self) -> None:
        ipc_dispatch = struct.unpack_from("<I", self.payload, 44 * 4)[0]
        cold = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold), self.magic)

        # Publish a live 720x480 ARGB8888 plane descriptor + Stage 6 HUD state.
        fb_arm = 0x34000000
        w, h, stride = 720, 480, 720 * 4
        self.mu.mem_map(fb_arm, 0x200000)

        # Descriptor ("OSD1", output, plane, src_addr, stride, x, y, w, h, photo_style) + AE block.
        desc = 0x331FEC40
        mbox = 0x331FECC0

        def write_state(
            *,
            shell_active: int,
            ae_meta: int,
            level_tenths: int,
            key_seq: int = 0,
            key_code: int = 0,
            tv_av: int = 0x0600 | (0x0300 << 16),
            sv: int = 0x0600,
            lens_av: int = 0,
            manual_tv_av: int = 0,
            photo_style: int = 1,
        ) -> None:
            fields = [
                0x4F534431,  # "OSD1"
                0,
                6,
                0x14000000,  # translates -> ARM cached 0x34000000
                stride,
                0,
                0,
                w,
                h,
                photo_style,
                tv_av,
                sv,
                lens_av,
                ae_meta,
                manual_tv_av,
                (level_tenths & 0xFFFF) | (0x0032 << 16),  # roll | pitch
            ]
            self.mu.mem_write(desc, struct.pack(f"<{len(fields)}I", *fields))
            # Stage6 input mailbox: [shell_active, key_code, key_seq, ring...]
            self.mu.mem_write(mbox, struct.pack("<16I", shell_active, key_code, key_seq, *([0] * 13)))

        def poll() -> int:
            return self._call(ipc_dispatch, 10, 0)

        def framebuffer() -> bytes:
            return bytes(self.mu.mem_read(fb_arm, h * stride))

        # 1. Sensor not ready: HUD renders with horizon gauge hidden.
        write_state(shell_active=2, ae_meta=0, level_tenths=0)
        self.assertGreater(poll(), 0)
        no_level_fb = framebuffer()

        # 2. Ready at 0.0 deg: gauge appears and differs from hidden-gauge frame.
        write_state(shell_active=2, ae_meta=1 << 24, level_tenths=0)
        self.assertGreater(poll(), 0)
        level_fb = framebuffer()
        self.assertNotEqual(level_fb, no_level_fb)
        # Perfectly level green horizon must be a single pixel row at y=240 (not 2px high).
        green = 0x739670FF  # StormTwilight af_lock_green (115,150,112)
        green_rows = []
        for y in range(200, 280):
            row = level_fb[y * stride : (y + 1) * stride]
            if any(struct.unpack_from("<I", row, x * 4)[0] == green for x in range(312, 408)):
                green_rows.append(y)
        self.assertEqual(green_rows, [240], "level horizon bar must be exactly 1px high at y=240")

        # 3. < 0.5 deg delta stays within hysteresis and does not redraw.
        write_state(shell_active=2, ae_meta=1 << 24, level_tenths=4)
        self.assertEqual(poll(), 1)
        self.assertEqual(framebuffer(), level_fb)

        # 4. +15.0 deg tilt redraws the bar and clears the old horizontal segment.
        write_state(shell_active=2, ae_meta=1 << 24, level_tenths=150)
        self.assertGreater(poll(), 0)
        tilt_fb = framebuffer()
        self.assertNotEqual(tilt_fb, level_fb)

        # 5. Returning to 0.0 deg erases tilted pixels (no ghosting).
        write_state(shell_active=2, ae_meta=1 << 24, level_tenths=0)
        self.assertGreater(poll(), 0)
        self.assertEqual(framebuffer(), level_fb)

        # 6. DISP key cycles HUD density in-place (Full -> Minimal).
        write_state(shell_active=2, ae_meta=1 << 24, level_tenths=0, key_seq=1, key_code=9)
        self.assertGreater(poll(), 0)
        self.assertNotEqual(framebuffer(), level_fb)

        # 7. Raw live AE jitter with unchanged manual M-mode readouts must not redraw (flicker).
        ready = 1 << 24
        m_meta = ready | (18 << 16) | (11 << 8) | 16  # mode M, ISO idx 11, EV raw 16 (0.0)
        manual = 1792 | (1024 << 16)  # 1/125, f/4.0
        write_state(
            shell_active=2,
            ae_meta=m_meta,
            level_tenths=0,
            tv_av=0x0700 | (0x0300 << 16),
            manual_tv_av=manual,
        )
        self.assertGreater(poll(), 0)
        stable_fb = framebuffer()
        for tick in range(16):
            write_state(
                shell_active=2,
                ae_meta=m_meta,
                level_tenths=0,
                tv_av=(0x0600 + tick * 16) | ((0x0300 + tick * 8) << 16),
                sv=0x0600 + tick * 8,
                manual_tv_av=manual,
            )
            self.assertEqual(poll(), 1, f"raw AE jitter must not redraw tick={tick}")
            self.assertEqual(framebuffer(), stable_fb)

        # 8. A manual exposure update on the same tick as a focus-cycle key must still apply
        #    (old code skipped telemetry when hud_key_handled and marked it stale forever).
        write_state(
            shell_active=2,
            ae_meta=m_meta,
            level_tenths=0,
            key_seq=1,
            key_code=4,
            manual_tv_av=1878 | (1024 << 16),
        )
        self.assertGreater(poll(), 0)
        focus_edit_fb = framebuffer()
        self.assertEqual(poll(), 1)
        self.assertEqual(framebuffer(), focus_edit_fb)

        # Fresh identical HUD entry with same manual readouts + focus right must match byte-for-byte.
        write_state(shell_active=0, ae_meta=0, level_tenths=0)
        self.assertEqual(poll(), 0)
        write_state(
            shell_active=2,
            ae_meta=m_meta,
            level_tenths=0,
            manual_tv_av=1878 | (1024 << 16),
        )
        self.assertGreater(poll(), 0)
        write_state(
            shell_active=2,
            ae_meta=m_meta,
            level_tenths=0,
            key_seq=1,
            key_code=9,
            manual_tv_av=1878 | (1024 << 16),
        )
        self.assertGreater(poll(), 0)
        write_state(
            shell_active=2,
            ae_meta=m_meta,
            level_tenths=0,
            key_seq=2,
            key_code=4,
            manual_tv_av=1878 | (1024 << 16),
        )
        self.assertGreater(poll(), 0)
        self.assertEqual(framebuffer(), focus_edit_fb)

        # 8b. Any green-snapped level value (±1.0° = ±10 tenths) renders a crisp 1px line at y=240,
        #     so physical sensor jitter of 0.1–0.9° never appears 2px tall.
        green = 0x739670FF
        for non_zero_level in (1, 4, 9):
            write_state(shell_active=0, ae_meta=0, level_tenths=0)
            self.assertEqual(poll(), 0)
            write_state(shell_active=2, ae_meta=ready, level_tenths=non_zero_level)
            self.assertGreater(poll(), 0)
            snap_fb = framebuffer()
            snap_rows = []
            for y in range(200, 280):
                row = snap_fb[y * stride : (y + 1) * stride]
                if any(struct.unpack_from("<I", row, x * 4)[0] == green for x in range(312, 408)):
                    snap_rows.append(y)
            self.assertEqual(
                snap_rows,
                [240],
                f"level snap roll={non_zero_level} tenths must be exactly 1px high",
            )

        # 9. Leaving HUD (shell_active == 0) clears the live plane back to transparent.
        write_state(shell_active=0, ae_meta=0, level_tenths=0)
        self.assertEqual(poll(), 0)
        self.assertTrue(all(b == 0 for b in framebuffer()[:stride * 4]))

        # 10. M-mode keeps the center viewfinder 100% transparent (no synthetic OSD tint overlay)
        #     while reflecting Panasonic's real 0x700FC718 meter in the bottom-right EV pill.
        write_state(
            shell_active=2,
            ae_meta=ready | (11 << 8) | (18 << 16),  # M mode, manual ISO index 11 (400)
            level_tenths=0,
            tv_av=1536 | (768 << 16),  # live preview 1/60, f/2.8
            sv=400 | (((-9) & 0xFFFF) << 16),  # direct ISO 400 + real 0x700FC718 -3.0 EV meter
            manual_tv_av=(12 * 256) | (1024 << 16),  # manual 1/4000, f/4.0
        )
        self.assertGreater(poll(), 0)
        tint_fb = framebuffer()
        tint_px = struct.unpack_from("<I", tint_fb, (120 * stride) + 100 * 4)[0]
        self.assertEqual(tint_px, 0, f"expected clean transparent viewfinder, got {tint_px:#010x}")

        # Leaving HUD again clears the preview tint back to fully transparent.
        write_state(shell_active=0, ae_meta=0, level_tenths=0)
        self.assertEqual(poll(), 0)
        self.assertTrue(all(b == 0 for b in framebuffer()[:stride * 4]))

    def test_new_fx_hooks_mode_b17_halation_light_leak_and_glitch_rack(self) -> None:
        from unicorn.arm_const import UC_ARM_REG_R3  # noqa: F401 (imported at top)

        w, h = 32, 16
        nbytes = w * h * 2
        # Seed a high-contrast YUYV buffer (bright center specular + midtone edges)
        seed_buf = bytearray(nbytes)
        for y in range(h):
            for x in range(0, w, 2):
                i = (y * w + x) * 2
                bright = 250 if (12 <= x < 20 and 5 <= y < 11) else 110
                seed_buf[i] = bright
                seed_buf[i + 1] = 128
                seed_buf[i + 2] = bright
                seed_buf[i + 3] = 128

        # 1. ModeB17 L1-cache 17^3 LUT pass
        self.mu.mem_write(MOCK_YUYV_ADDR, bytes(seed_buf))
        self.assertEqual(self._call(self.fn_apply_mode_b17, MOCK_YUYV_ADDR, nbytes), 0)

        # 2. Analog Film Halation (all modes, including tuned/new presets)
        for hal_mode in range(1, 10):
            self.mu.mem_write(MOCK_YUYV_ADDR, bytes(seed_buf))
            self.assertEqual(self._call(self.fn_apply_halation, MOCK_YUYV_ADDR, w, h, hal_mode), 0)
            hal_out = bytes(self.mu.mem_read(MOCK_YUYV_ADDR, nbytes))
            self.assertNotEqual(hal_out, bytes(seed_buf), f"halation mode {hal_mode}")

        # 3. Analog Light Leak (DualEdge = 3, seed = 42)
        self.mu.mem_write(MOCK_YUYV_ADDR, bytes(seed_buf))
        self.assertEqual(self._call(self.fn_apply_light_leak, MOCK_YUYV_ADDR, w, h, 3, 42), 0)
        leak_out = bytes(self.mu.mem_read(MOCK_YUYV_ADDR, nbytes))
        self.assertNotEqual(leak_out, bytes(seed_buf))

        # 4. 12-stage Modular Glitch Rack (PIN MATRIX + BAYER SLIP + WAVE FOLD = bits 5,8,11)
        mask = (1 << 5) | (1 << 8) | (1 << 11)
        self.mu.mem_write(MOCK_YUYV_ADDR, bytes(seed_buf))
        self.assertEqual(
            self._call(self.fn_apply_glitch_rack, MOCK_YUYV_ADDR, w, h, mask, 0x1337), 0
        )
        glitch_out = bytes(self.mu.mem_read(MOCK_YUYV_ADDR, nbytes))
        self.assertNotEqual(glitch_out, bytes(seed_buf))

        # 5. Retro hardware dithering (MAC_1984_1BIT = 1 & GAMEBOY_1998 = 2)
        for retro_code in (1, 2):
            self.mu.mem_write(MOCK_YUYV_ADDR, bytes(seed_buf))
            self.assertEqual(
                self._call(self.fn_apply_retro_dither, MOCK_YUYV_ADDR, w, h, retro_code), 0
            )
            self.assertNotEqual(bytes(self.mu.mem_read(MOCK_YUYV_ADDR, nbytes)), bytes(seed_buf))

        # 8. 1990s Analog Quartz-Date Stamp with red-orange halation (64x48 min ROI)
        dw, dh = 64, 48
        dbytes = dw * dh * 2
        dark_buf = bytes([24, 128] * (dw * dh))
        self.mu.mem_write(MOCK_YUYV_ADDR, dark_buf)
        self.assertEqual(self._call(self.fn_apply_date_stamp, MOCK_YUYV_ADDR, dw, dh, 1), 0)
        self.assertNotEqual(bytes(self.mu.mem_read(MOCK_YUYV_ADDR, dbytes)), dark_buf)

        # 9. Day-1 Hardware Bridge: telemetry/RTC sync, 512B SD config round-trip, live tick & unified still pipeline
        exp_packed = 250 | (17 << 16)
        lens_packed = 400 | (20 << 16) | (20 << 24)
        rtc_packed = 26 | (12 << 7) | (13 << 11) | (20 << 16) | (15 << 21)
        self.assertEqual(
            self._call(self.fn_sync_camera_telemetry, exp_packed, lens_packed, rtc_packed), 0
        )
        cfg_addr = MOCK_YUYV_ADDR + 0x10000
        self.assertEqual(self._call(self.fn_save_config_bytes, cfg_addr, 512), 512)
        self.assertEqual(self._call(self.fn_load_config_bytes, cfg_addr, 512), 0)
        _ = self._call(self.fn_tick_live_view)
        self.mu.mem_write(MOCK_YUYV_ADDR, dark_buf)
        stages = self._call(self.fn_process_still_frame, MOCK_YUYV_ADDR, dw, dh)
        self.assertNotEqual(stages, 0xFFFFFFFF)
        _ = self._call(self.fn_render_focus_peaking_osd, MOCK_YUYV_ADDR, OSD_FB_BASE, dw, dh)

        # 10. Bare-metal live YUYV histogram feed + battery/shots/level telemetry sync
        self.assertEqual(self._call(self.fn_sync_hud_sensors, 74, 315, 0), 0)
        hist_flags = self._call(self.fn_update_histogram_yuyv, MOCK_YUYV_ADDR, dw, dh)
        self.assertNotEqual(hist_flags, 0xFFFFFFFF)

    def test_ext_silk_fine_and_amber_edge_yuyv_guard_bytes(self) -> None:
        import zlib

        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold_start), 0x53545231)

        # Build a valid STEX v1 sector: slot 0 = Silk (0) + Fine (wire ID 5) + AmberEdge (0) + 1/16 (1).
        ext = bytearray(512)
        ext[0:4] = b"STEX"
        ext[4] = 1
        ext[5] = 0
        struct.pack_into("<H", ext, 6, 96)
        slot0 = 8
        ext[slot0 + 0] = 0  # GrainTexture::Silk
        ext[slot0 + 1] = 5  # GrainStrength::Fine (legacy wire ID 5)
        ext[slot0 + 2] = 0  # GrainSize::Small
        ext[slot0 + 3] = 0  # DiffusionProfile::AmberEdge
        ext[slot0 + 4] = 1  # DiffusionGrade::Grade1_16
        struct.pack_into("<I", ext, 508, zlib.crc32(ext[:508]))

        ext_addr = MOCK_YUYV_ADDR + 0x10000
        self.mu.mem_write(ext_addr, bytes(ext))
        self.assertEqual(self._call(self.fn_load_config_bytes, ext_addr, 512), 0)

        w, h = 64, 48
        nbytes = w * h * 2
        guard = b"\xA5" * 32
        # High-contrast fixture with a bright specular block so AmberEdge 1/16 and Silk Fine both respond.
        fixture = bytearray()
        for y in range(h):
            for x in range(0, w, 2):
                bright = (20 <= x < 44) and (14 <= y < 34)
                y0 = 248 if bright else 112
                y1 = 248 if bright else 116
                fixture.extend((y0, 128, y1, 128))
        self.assertEqual(len(fixture), nbytes)

        buf_addr = MOCK_YUYV_ADDR + 64
        self.mu.mem_write(buf_addr - 32, guard)
        self.mu.mem_write(buf_addr, bytes(fixture))
        self.mu.mem_write(buf_addr + nbytes, guard)

        stages = self._call(self.fn_process_still_frame, buf_addr, w, h)
        self.assertNotEqual(stages, 0xFFFFFFFF)
        # Bit 5 = grain ran; bit 16 = optical diffusion ran.
        self.assertTrue(stages & (1 << 5), f"expected grain bit 5 in stages=0x{stages:x}")
        self.assertTrue(stages & (1 << 16), f"expected diffusion bit 16 in stages=0x{stages:x}")

        out = bytes(self.mu.mem_read(buf_addr, nbytes))
        self.assertNotEqual(out, bytes(fixture), "Silk Fine + AmberEdge 1/16 must alter packed YUYV")
        self.assertEqual(bytes(self.mu.mem_read(buf_addr - 32, 32)), guard)
        self.assertEqual(bytes(self.mu.mem_read(buf_addr + nbytes, 32)), guard)

    def test_video_hook_lifecycle_passthrough_guard_bytes_and_still_isolation(self) -> None:
        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        video_hook = struct.unpack_from("<I", self.payload, 43 * 4)[0]
        capture = struct.unpack_from("<I", self.payload, 33 * 4)[0]
        self.assertEqual(self._call(cold_start), 0x53545231)

        base = 0x35000000
        self.mu.mem_map(base, 0x200000)
        desc_addr = base
        stats_addr = base + 0x100
        frame_addr = base + 0x1000
        guard = b"\xA5" * 32
        w, h = 64, 48
        nbytes = w * h * 2
        source = bytes([44, 128, 180, 128]) * (w * h // 2)
        self.mu.mem_write(frame_addr - 32, guard)
        self.mu.mem_write(frame_addr, source)
        self.mu.mem_write(frame_addr + nbytes, guard)
        self.mu.mem_write(
            desc_addr, struct.pack("<5I4sI", frame_addr, nbytes, w, h, w * 2, b"YUYV", 1)
        )

        # Mock downstream stock encoder sink at CALLER_BASE + 0x200 (counts calls & returns 0).
        sink_addr = CALLER_BASE + 0x200
        self.mu.mem_write(sink_addr, bytes.fromhex("0000a0e31eff2fe1"))  # mov r0, #0; bx lr
        sink_calls = []

        def on_sink(uc, address, size, user_data):
            sink_calls.append(uc.reg_read(UC_ARM_REG_R0))

        self.mu.hook_add(UC_HOOK_CODE, on_sink, begin=sink_addr, end=sink_addr)

        # Enable observer (event 6), START (event 1), feed 3 frames (event 2), STOP (event 3).
        self.assertEqual(self._call(video_hook, 6, 0, 0, stats_addr), 0)
        self.assertEqual(self._call(video_hook, 1, 0, 0, stats_addr), 0)
        for _ in range(3):
            self.assertEqual(self._call(video_hook, 2, desc_addr, sink_addr, stats_addr), 0)
        self.assertEqual(self._call(video_hook, 3, 0, 0, stats_addr), 0)

        # Exactly 3 downstream handoffs, frame bytes & guard bands 100% unchanged.
        self.assertEqual(len(sink_calls), 3)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr, nbytes)), source)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr - 32, 32)), guard)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr + nbytes, 32)), guard)

        st = struct.unpack("<9I", self.mu.mem_read(stats_addr, 36))
        self.assertEqual(st[0], 0)  # Idle
        self.assertEqual(st[1], 1)  # Enabled
        self.assertEqual(st[2], 1)  # clip_count
        self.assertEqual(st[4], 3)  # clip_frames
        self.assertEqual(st[5], 3)  # total_frames
        self.assertEqual(st[6], 0)  # rejected_frames

        # Restart (1) -> invalid format rejected without calling sink -> ABORT (4).
        self.assertEqual(self._call(video_hook, 1, 0, 0, stats_addr), 0)
        bad_desc = base + 0x200
        self.mu.mem_write(
            bad_desc, struct.pack("<5I4sI", frame_addr, nbytes, w, h, w * 2, b"RGBA", 1)
        )
        self.assertEqual(self._call(video_hook, 2, bad_desc, sink_addr, stats_addr), 0xFFFFFFFF)
        self.assertEqual(len(sink_calls), 3)
        self.assertEqual(self._call(video_hook, 4, 0, 0, stats_addr), 0)

        # Subsequent still capture works cleanly after video recording stop/abort.
        self.assertNotEqual(self._call(capture, desc_addr), 0xFFFFFFFF)

    def test_ipc_dispatch_ping_cold_start_and_mn103_ptr_translation(self) -> None:
        ipc_dispatch = struct.unpack_from("<I", self.payload, 44 * 4)[0]
        ipc_native_cb = struct.unpack_from("<I", self.payload, 45 * 4)[0]

        # 1. PING (cmd=0) and unknown cmd (cmd=99) must NOT touch LUT_ARENA (0x33100000..0x33200000).
        arena_touches: list[int] = []

        def on_arena_mem(_uc, _access, address, _size, _value, _user_data):
            arena_touches.append(address)

        h_arena = self.mu.hook_add(
            UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
            on_arena_mem,
            begin=ARENA_BASE,
            end=ARENA_BASE + ARENA_SIZE - 1,
        )
        self.assertEqual(self._call(ipc_dispatch, 0, 0), 0x53545231)
        self.assertEqual(self._call(ipc_dispatch, 99, 0), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 3, 0x13000040), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 3, 0x13100040), 0xFFFFFFFF)
        # Native IPC callback wrapper (word 45): PING packet [0, 0] also touches zero arena bytes.
        pkt_addr = CALLER_BASE + 0x400
        self.mu.mem_write(pkt_addr, struct.pack("<II", 0, 0))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 8), 0x53545231)
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 4), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_native_cb, 0, 8), 0xFFFFFFFF)
        self.assertEqual(arena_touches, [], "PING / invalid IPC commands must not touch LUT_ARENA")
        self.mu.hook_del(h_arena)

        # 2. COLD_START (cmd=1) initializes LUT_ARENA and returns STR1.
        self.assertEqual(self._call(ipc_dispatch, 1, 0), 0x53545231)
        # Remaining IPC commands validate null/missing command arguments cleanly.
        self.assertEqual(self._call(ipc_dispatch, 7, 0), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 8, 0), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 9, 0), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 9, 0xB31FEC40), 0xFFFFFFFF)

        # 3. CAPTURE_FRAME (cmd=3) & PREVIEW_FRAME (cmd=4) translate MN103 0x14000000 -> ARM 0x34000000.
        arm_base = 0x34000000
        self.mu.mem_map(arm_base, 0x100000)
        desc_arm = arm_base + 0x100
        desc_mn103 = 0x14000100
        frame_arm = arm_base + 0x1000
        w, h = 16, 16
        nbytes = w * h * 2
        self.mu.mem_write(frame_arm, bytes([128, 128, 128, 128]) * (w * h // 2))
        self.mu.mem_write(
            desc_arm, struct.pack("<5I4sI", frame_arm, nbytes, w, h, w * 2, b"YUYV", 1)
        )
        self.assertNotEqual(self._call(ipc_dispatch, 4, desc_mn103), 0xFFFFFFFF)
        self.assertNotEqual(self._call(ipc_dispatch, 3, desc_mn103), 0xFFFFFFFF)
        # RELOAD_STAGE3B_CONFIG accepts the translated Stage 4a config buffer and rejects invalid magic.
        self.mu.mem_write(0x331FEA00, bytes(512))
        self.assertEqual(self._call(ipc_dispatch, 8, 0xB31FEA00), 1)

        # 4. LIVE_FRAME (cmd=2) with invalid/null pointer returns INVALID without faulting.
        self.assertEqual(self._call(ipc_dispatch, 2, 0), 0xFFFFFFFF)

        # 5. SELECT_SLOT (cmd=5) & SET_FALLBACK (cmd=6) + 12-byte synchronous reply mailbox + DCCMVAC.
        reply_arm = arm_base + 0x800
        reply_mn103 = 0x14000800
        self.mu.mem_write(reply_arm, struct.pack("<II", 0, 0))
        # Reject reply_ptr inside pool10 before dispatching
        self.mu.mem_write(pkt_addr, struct.pack("<III", 5, 2, 0x13100040))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 12), 0xFFFFFFFF)
        # Valid 12-byte SELECT_SLOT(2) -> writes [2, STR1] to reply_arm
        self.mu.mem_write(pkt_addr, struct.pack("<III", 5, 2, reply_mn103))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 12), 2)
        self.assertEqual(struct.unpack("<II", self.mu.mem_read(reply_arm, 8)), (2, 0x53545231))
        # Hook stock L1+L2 clean+invalidate (0x00030AF2) / DCCMVAC on fast SET_FALLBACK calls
        flush_hits = [0]

        def on_code(uc, address, size, _ud):
            if address == 0x00030AF2:
                flush_hits[0] += 1
            elif size == 4:
                w_op = struct.unpack("<I", uc.mem_read(address, 4))[0]
                if (w_op & 0xFFFF0FFF) == 0xEE070F3A:
                    flush_hits[0] += 1

        h_code = self.mu.hook_add(UC_HOOK_CODE, on_code)
        self.mu.ctl_remove_cache(CODE_BASE, CODE_BASE + CODE_SIZE)
        self.mu.ctl_remove_cache(0x00030000, 0x00031000)
        # SET_FALLBACK(1) -> StockFallbackMode, then SET_FALLBACK(0) -> CustomShellActive
        self.mu.mem_write(pkt_addr, struct.pack("<III", 6, 1, reply_mn103))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 12), 1)
        self.assertEqual(struct.unpack("<II", self.mu.mem_read(reply_arm, 8)), (1, 0x53545231))
        self.assertGreaterEqual(flush_hits[0], 1)
        self.mu.mem_write(pkt_addr, struct.pack("<III", 6, 0, reply_mn103))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 12), 0)
        self.assertEqual(self._call(ipc_dispatch, 5, 15), 0xFFFFFFFF)
        self.assertEqual(self._call(ipc_dispatch, 6, 2), 0xFFFFFFFF)
        self.mu.hook_del(h_code)

    def test_ext_extreme_rack_all_effects_and_modulation_yuyv_guard_bytes(self) -> None:
        import zlib

        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold_start), 0x53545231)

        # Exercise all 4 core + 36 ExtremeRack expansion effects and all 9 ModSource paths
        # on bare-metal ARMv7-A in 6-stage batches via STEX v1.
        all_effects = (
            list(range(1, 5))
            + list(range(10, 18))
            + list(range(20, 28))
            + list(range(30, 38))
            + list(range(40, 48))
            + list(range(50, 54))
        )

        w, h = 16, 16
        nbytes = w * h * 2
        guard = b"\xA5" * 32
        fixture = bytearray()
        for y in range(h):
            for x in range(0, w, 2):
                y0 = 40 + ((x * 11 + y * 9) % 190)
                y1 = 40 + (((x + 1) * 11 + y * 9) % 190)
                u = 96 + ((x * 5 + y * 3) % 64)
                v = 96 + ((x * 3 + y * 7) % 64)
                fixture.extend((y0, u, y1, v))
        self.assertEqual(len(fixture), nbytes)

        ext_addr = MOCK_YUYV_ADDR + 0x10000
        buf_addr = MOCK_YUYV_ADDR + 64
        self.mu.mem_write(buf_addr - 32, guard)
        self.mu.mem_write(buf_addr + nbytes, guard)

        for batch_idx in range(0, len(all_effects), 6):
            batch = all_effects[batch_idx : batch_idx + 6]
            ext = bytearray(512)
            ext[0:4] = b"STEX"
            ext[4] = 1
            ext[5] = 0
            struct.pack_into("<H", ext, 6, 96)
            rack_off = 8 + 20  # slot 0 extreme_rack_bytes (36 bytes)
            ext[rack_off + 0] = 1  # version
            ext[rack_off + 1] = 100  # global_intensity
            struct.pack_into("<H", ext, rack_off + 2, 0x1337 + batch_idx)
            ext[rack_off + 4] = 1  # seed_locked
            for i, fx_id in enumerate(batch):
                st = rack_off + 6 + i * 5
                ext[st + 0] = fx_id
                ext[st + 1] = 65
                ext[st + 2] = ((batch_idx + i) % 9) + 1  # ModSource 1..=9 (incl. RadialDistance=7)
                ext[st + 3] = 25  # positive mod_depth
                ext[st + 4] = 1  # enabled
            struct.pack_into("<I", ext, 508, zlib.crc32(ext[:508]))

            self.mu.mem_write(ext_addr, bytes(ext))
            self.assertEqual(self._call(self.fn_load_config_bytes, ext_addr, 512), 0)
            self.mu.mem_write(buf_addr, bytes(fixture))

            stages = self._call(self.fn_process_still_frame, buf_addr, w, h)
            self.assertNotEqual(stages, 0xFFFFFFFF)
            self.assertTrue(stages & (1 << 7), f"expected glitch bit 7 in stages=0x{stages:x}")
            out = bytes(self.mu.mem_read(buf_addr, nbytes))
            self.assertNotEqual(out, bytes(fixture), f"batch {batch} must modify YUYV")
            self.assertEqual(bytes(self.mu.mem_read(buf_addr - 32, 32)), guard)
            self.assertEqual(bytes(self.mu.mem_read(buf_addr + nbytes, 32)), guard)

    def test_ext_darkroom_film_stocks_and_all_lens_profiles_yuyv_guard_bytes(self) -> None:
        import zlib

        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        self.assertEqual(self._call(cold_start), 0x53545231)

        w, h = 32, 24
        nbytes = w * h * 2
        guard = b"\xA5" * 32
        fixture = bytearray()
        for y in range(h):
            for x in range(0, w, 2):
                bright = (10 <= x < 22) and (6 <= y < 18)
                y0 = 232 if bright else 76 + ((x * 5 + y * 3) % 60)
                y1 = 232 if bright else 80 + ((x * 5 + y * 3) % 60)
                u = 160 if bright else 118
                v = 185 if bright else 134
                fixture.extend((y0, u, y1, v))
        self.assertEqual(len(fixture), nbytes)

        ext_addr = MOCK_YUYV_ADDR + 0x10000
        buf_addr = MOCK_YUYV_ADDR + 64
        self.mu.mem_write(buf_addr - 32, guard)
        self.mu.mem_write(buf_addr + nbytes, guard)

        def run_stex(fields: dict[int, int]) -> bytes:
            ext = bytearray(512)
            ext[0:4] = b"STEX"
            ext[4] = 1
            ext[5] = 0
            struct.pack_into("<H", ext, 6, 96)
            for off, val in fields.items():
                ext[8 + off] = val & 0xFF
            struct.pack_into("<I", ext, 508, zlib.crc32(ext[:508]))
            self.mu.mem_write(ext_addr, bytes(ext))
            self.assertEqual(self._call(self.fn_load_config_bytes, ext_addr, 512), 0)
            self.mu.mem_write(buf_addr, bytes(fixture))
            stages = self._call(self.fn_process_still_frame, buf_addr, w, h)
            self.assertNotEqual(stages, 0xFFFFFFFF)
            self.assertEqual(bytes(self.mu.mem_read(buf_addr - 32, 32)), guard)
            self.assertEqual(bytes(self.mu.mem_read(buf_addr + nbytes, 32)), guard)
            return bytes(self.mu.mem_read(buf_addr, nbytes))

        # 1. Retired LensProfile modes are safe no-ops on packed YUYV with guard bytes verified.
        for lens_id in (1, 2, 3, 4, 5):
            out_lens = run_stex({14: lens_id, 15: 17})
            self.assertEqual(out_lens, bytes(fixture), f"retired lens_id={lens_id} must be no-op")

        # 2. Exercise Virtual Darkroom film stocks + dev processes + print responses via 33^3 LUT rebake.
        rebake_fn = struct.unpack_from("<I", self.payload, 7 * 4)[0]
        for stock_id, proc_id, print_id in ((1, 1, 1), (2, 2, 2), (3, 3, 0), (4, 4, 1)):
            run_stex(
                {
                    5: stock_id,
                    6: 2,  # +2 EV push
                    56: proc_id,
                    57: print_id,
                    58: 4,  # yellow_filter
                }
            )
            self.assertEqual(self._call(rebake_fn, 0), 1)

    def test_p17_stock_and_passthrough_replay_registers_flags_stack_and_zero_arena_before_init(
        self,
    ) -> None:
        """P1.7: Replay stock vs pass-through paths in Unicorn comparing continuation PC,
        CPSR/Thumb state & flags, callee-saved regs, stack/buffer guards, exact single return,
        and zero arena accesses before cold-start initialization.
        """
        from unicorn import UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE
        from unicorn.arm_const import (
            UC_ARM_REG_CPSR,
            UC_ARM_REG_PC,
            UC_ARM_REG_R4,
            UC_ARM_REG_R5,
            UC_ARM_REG_R6,
            UC_ARM_REG_R7,
            UC_ARM_REG_R8,
            UC_ARM_REG_R9,
            UC_ARM_REG_R10,
            UC_ARM_REG_R11,
        )

        callee_regs = (
            UC_ARM_REG_R4,
            UC_ARM_REG_R5,
            UC_ARM_REG_R6,
            UC_ARM_REG_R7,
            UC_ARM_REG_R8,
            UC_ARM_REG_R9,
            UC_ARM_REG_R10,
            UC_ARM_REG_R11,
        )
        sentinel_regs = {r: 0x11110000 + i for i, r in enumerate(callee_regs)}

        # 1. Monitor the entire LUT_ARENA before initialization: disabled stock pass-through
        # must execute with ZERO arena reads or writes.
        arena_accesses: list[tuple[int, int]] = []

        def on_arena_mem(_uc, access, addr, size, _value, _user):
            arena_accesses.append((access, addr))

        arena_hook = self.mu.hook_add(
            UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE,
            on_arena_mem,
            begin=ARENA_BASE,
            end=ARENA_BASE + ARENA_SIZE - 1,
        )

        # Synthetic Thumb-2 stock routine at CALLER_BASE+0x1000:
        #   0x00: add r0, r0, r1 (0x1840)
        #   0x02: bx lr          (0x4770)
        # Stock caller at CALLER_BASE+0x1040:
        #   0x00: blx r3         (0x4798) -> calls target, continues at +0x02
        #   0x02: str r0, [r2]   (0x6010) -> single observable stock memory write
        #   0x04: nop            (0xBF00) -> stop address
        stock_fn = CALLER_BASE + 0x1000
        caller_fn = CALLER_BASE + 0x1040
        out_word = CALLER_BASE + 0x1080
        self.mu.mem_write(stock_fn, struct.pack("<HH", 0x1840, 0x4770))
        self.mu.mem_write(caller_fn, struct.pack("<HHH", 0x4798, 0x6010, 0xBF00))

        # Disabled pass-through stub (simply branches straight to stock_fn with zero arena touch):
        #   mov pc, r12 -> instead use Thumb `bx r12` (0x4760)
        passthru_fn = CALLER_BASE + 0x1020
        self.mu.mem_write(passthru_fn, struct.pack("<H", 0x4760))

        def replay_thumb(target_thumb: int) -> dict:
            sp = CALLER_BASE + ARENA_SIZE - 0x200
            stack_guard = struct.pack("<8I", *([0xCAFEBABE] * 8))
            self.mu.mem_write(sp - 32, stack_guard)
            self.mu.mem_write(out_word, struct.pack("<I", 0))
            # Set CPSR (SVC mode 0x13 + Thumb bit 0x20 + N/C flags) BEFORE writing banked SP/LR.
            init_cpsr = 0xA0000033
            self.mu.reg_write(UC_ARM_REG_CPSR, init_cpsr)
            self.mu.reg_write(UC_ARM_REG_SP, sp)
            self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
            for reg, val in sentinel_regs.items():
                self.mu.reg_write(reg, val)
            self.mu.reg_write(UC_ARM_REG_R0, 0x1234)
            self.mu.reg_write(UC_ARM_REG_R1, 0x0056)
            self.mu.reg_write(UC_ARM_REG_R2, out_word)
            self.mu.reg_write(UC_ARM_REG_R3, target_thumb | 1)
            from unicorn.arm_const import UC_ARM_REG_R12
            self.mu.reg_write(UC_ARM_REG_R12, stock_fn | 1)

            returns = [0]

            def count_cont(_uc, addr, _sz, _ud):
                if addr == caller_fn + 2:
                    returns[0] += 1

            ch = self.mu.hook_add(UC_HOOK_CODE, count_cont, begin=caller_fn, end=caller_fn + 6)
            try:
                self.mu.emu_start(caller_fn | 1, caller_fn + 4)
            finally:
                self.mu.hook_del(ch)

            return {
                "pc": int(self.mu.reg_read(UC_ARM_REG_PC)),
                "cpsr": int(self.mu.reg_read(UC_ARM_REG_CPSR)),
                "r0": int(self.mu.reg_read(UC_ARM_REG_R0)),
                "sp": int(self.mu.reg_read(UC_ARM_REG_SP)),
                "regs": {r: int(self.mu.reg_read(r)) for r in callee_regs},
                "out_word": struct.unpack("<I", self.mu.mem_read(out_word, 4))[0],
                "stack_guard": bytes(self.mu.mem_read(sp - 32, 32)),
                "return_count": returns[0],
            }

        stock_res = replay_thumb(stock_fn)
        passthru_res = replay_thumb(passthru_fn)
        self.assertEqual(stock_res, passthru_res)
        self.assertEqual(stock_res["pc"], caller_fn + 4)
        self.assertEqual(stock_res["cpsr"] & 0x20, 0x20)  # Thumb state preserved
        self.assertEqual(stock_res["out_word"], 0x128A)
        self.assertEqual(stock_res["return_count"], 1)
        self.assertEqual(
            arena_accesses, [], f"Expected zero arena accesses before init, got {arena_accesses[:5]}"
        )
        self.mu.hook_del(arena_hook)

        # 2. Exercise uninitialized, disabled, and busy pass-through paths on firmware adapters
        # with caller frame & stack guard regions intact.
        capture_fn = struct.unpack_from("<I", self.payload, 33 * 4)[0]
        preview_fn = struct.unpack_from("<I", self.payload, 36 * 4)[0]
        video_fn = struct.unpack_from("<I", self.payload, 43 * 4)[0]
        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]

        guard = b"\xA5" * 32
        frame_bytes = bytes((i * 17 + 33) & 0xFF for i in range(16 * 16 * 2))
        frame_addr = MOCK_YUYV_ADDR + 64
        desc_addr = MOCK_YUYV_ADDR + 0x2000
        self.mu.mem_write(frame_addr - 32, guard)
        self.mu.mem_write(frame_addr, frame_bytes)
        self.mu.mem_write(frame_addr + len(frame_bytes), guard)
        # CameraFrame layout: data_ptr, bytes, width, height, stride, fourcc(YUYV), owner(1), reserved
        self.mu.mem_write(
            desc_addr,
            struct.pack("<8I", frame_addr, len(frame_bytes), 16, 16, 32, 0x56595559, 1, 0),
        )

        # Uninitialized adapter calls must fail cleanly without mutating pixels or guard bytes.
        for fn in (capture_fn, preview_fn):
            for reg, val in sentinel_regs.items():
                self.mu.reg_write(reg, val)
            rc = self._call(fn, desc_addr)
            self.assertEqual(rc, 0xFFFFFFFF)
            for reg, val in sentinel_regs.items():
                self.assertEqual(int(self.mu.reg_read(reg)), val)
            self.assertEqual(bytes(self.mu.mem_read(frame_addr, len(frame_bytes))), frame_bytes)
            self.assertEqual(bytes(self.mu.mem_read(frame_addr - 32, 32)), guard)
            self.assertEqual(bytes(self.mu.mem_read(frame_addr + len(frame_bytes), 32)), guard)

        # After cold start, video hook disabled/invalid/idle returns cleanly with zero pixel mutations.
        self.assertEqual(self._call(cold_start), 0x53545231)
        rc_vid = self._call(video_fn, 2, desc_addr, 0, 0)  # FRAME while not recording -> pass-through
        self.assertEqual(rc_vid, 0xFFFFFFFF)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr, len(frame_bytes))), frame_bytes)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr - 32, 32)), guard)
        self.assertEqual(bytes(self.mu.mem_read(frame_addr + len(frame_bytes), 32)), guard)

    def test_stage5_nv16_still_fx_and_all_glitch_layers(self) -> None:
        """Exercises the bare-metal ARMv7-A Stage 5 NV16 still pipeline (`IPC_CMD_STAGE5_GRADE_STILL = 11`)
        across all 13 wired GlitchRack NV16 layers + Halation + Grain + Light Leak + Date Stamp,
        plus the `src_uv == 0` luma fallback, `photo_style` zero-FX fast path, and guard checks."""
        import zlib

        cold_start = struct.unpack_from("<I", self.payload, 30 * 4)[0]
        save_cfg = struct.unpack_from("<I", self.payload, 22 * 4)[0]
        load_cfg = struct.unpack_from("<I", self.payload, 21 * 4)[0]
        ipc_dispatch = struct.unpack_from("<I", self.payload, 44 * 4)[0]
        self.assertEqual(self._call(cold_start), self.magic)

        # Save default 512 B config, enable all 13 NV16 GlitchRack layers + Halation + Grain +
        # Light Leak + Date Stamp on Slot 0 (Photo Style 1), leave Slot 1 (Photo Style 2) clean.
        cfg_addr = 0x331FEA00
        self.assertEqual(self._call(save_cfg, cfg_addr, 512), 512)
        cfg = bytearray(self.mu.mem_read(cfg_addr, 512))
        p0 = 16 + 2 + 24
        cfg[p0 + 12] = 3                          # GrainAlgorithm::OrganicHalide (luma + dye chroma)
        cfg[p0 + 13] = 2 | (1 << 4)               # GrainStrength::Strong | GrainSize::Medium
        cfg[p0 + 14] = 1 | (1 << 4)               # Halation::Cine800T | LightLeak::WarmCorner
        struct.pack_into("<H", cfg, p0 + 15, 0xFFFF)  # GlitchRack layers 0..15
        # Pack 50% (code=10) into all 22 5-bit GlitchRack amount slots (bytes p0+17..29 and p0+34..36)
        packed = bytearray(14)
        for idx in range(22):
            bit = idx * 5
            for b in range(5):
                if (10 >> b) & 1:
                    packed[(bit + b) // 8] |= 1 << ((bit + b) % 8)
        cfg[p0 + 17 : p0 + 29] = packed[:12]
        cfg[p0 + 34 : p0 + 36] = packed[12:14]
        cfg[p0 + 33] = 1                          # DateStampMode::Quartz90s
        cfg[p0 + 36] = 2                          # Halation::Cine800T extended byte
        cfg[p0 + 37] = 0x3F | 0xC0                # GlitchRack layers 16..21 + packed amounts
        struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(cfg))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)

        w, h, stride = 64, 64, 64
        y_arm, uv_arm = 0x36200000, 0x36300000
        y_mn103, uv_mn103 = 0x16200000, 0x16300000
        self.mu.mem_map(y_arm, 0x100000)
        self.mu.mem_map(uv_arm, 0x100000)
        raw_y = bytes(((i * 19 + 41) ^ (i >> 2)) & 0xFF for i in range(stride * h))
        raw_uv = bytes(((i * 13 + 97) ^ (i >> 3)) & 0xFF for i in range(stride * h))
        desc_arm = 0x331FED00

        # 1. Full NV16 pipeline (format 57 with non-zero upper-16 bits 0x00010039) on Photo Style 1:
        #    first pass exercises legacy Grain + Halation + Light Leak + all 13 GlitchRack layers + Date Stamp.
        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(uv_arm, raw_uv)
        self.mu.mem_write(
            desc_arm,
            struct.pack(
                "<14I",
                0x59433531, y_mn103, stride, w, h, 0x00010039, 1, 0, 0, 0, 0, 0, uv_mn103, stride,
            ),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm, 4))[0], 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm + 28, 4))[0], self.magic)
        self.assertNotEqual(bytes(self.mu.mem_read(y_arm, stride * h)), raw_y)
        self.assertNotEqual(bytes(self.mu.mem_read(uv_arm, stride * h)), raw_uv)

        # 1b. Load STEX v1 sector enabling Diffusion + Lens Profile + Calibrated Grain Texture
        #     so every branch of `stage5_apply_nv16_pipeline` is exercised on bare-metal ARMv7-A.
        stex = bytearray(512)
        stex[0:4] = b"STEX"
        stex[4] = 1
        struct.pack_into("<H", stex, 6, 96)
        stex[8 + 0] = 0   # GrainTexture::Silk
        stex[8 + 1] = 5   # GrainStrength::Fine
        stex[8 + 2] = 0   # GrainSize::Small
        stex[8 + 3] = 0   # DiffusionProfile::AmberEdge
        stex[8 + 4] = 1   # DiffusionGrade::Grade1_16
        stex[8 + 14] = 1  # LensProfile::Helios58
        struct.pack_into("<I", stex, 508, zlib.crc32(stex[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(stex))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)

        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(uv_arm, raw_uv)
        self.mu.mem_write(
            desc_arm,
            struct.pack(
                "<14I",
                0x59433531, y_mn103, stride, w, h, 57, 1, 0, 0, 0, 0, 0, uv_mn103, stride,
            ),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertNotEqual(bytes(self.mu.mem_read(y_arm, stride * h)), raw_y)
        self.assertNotEqual(bytes(self.mu.mem_read(uv_arm, stride * h)), raw_uv)

        # Clear STEX back to Off for Slot 1 zero-FX check.
        stex_off = bytearray(512)
        stex_off[0:4] = b"STEX"
        stex_off[4] = 1
        struct.pack_into("<H", stex_off, 6, 96)
        struct.pack_into("<I", stex_off, 508, zlib.crc32(stex_off[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(stex_off))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)

        # 2. Zero-FX fast path on clean Slot 1 (`IPC_CMD_SELECT_SLOT = 5`): planes must stay bit-exact
        #    even when Panasonic's stock Photo Style is 0 (Standard).
        self.assertEqual(self._call(ipc_dispatch, 5, 1), 1)
        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(uv_arm, raw_uv)
        self.mu.mem_write(
            desc_arm,
            struct.pack(
                "<14I",
                0x59433531, y_mn103, stride, w, h, 17, 0, 0, 0, 0, 0, 0, uv_mn103, stride,
            ),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(bytes(self.mu.mem_read(y_arm, stride * h)), raw_y)
        self.assertEqual(bytes(self.mu.mem_read(uv_arm, stride * h)), raw_uv)

        # 3. Y-plane fallback (`src_uv == 0`): bit-exact on clean Slot 1, config-driven FX on Slot 0,
        #    plus POOL10/LUT_ARENA guard (`0x93100000` -> `0x33100000` returns status 3) and invalid dim guard (status 1).
        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 3, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(bytes(self.mu.mem_read(y_arm, stride * h)), raw_y)

        # Switch back to FX-enabled Slot 0 and verify Y-only fallback applies Date Stamp + Grain + GlitchRack.
        self.assertEqual(self._call(ipc_dispatch, 5, 0), 0)
        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 3, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertNotEqual(bytes(self.mu.mem_read(y_arm, stride * h)), raw_y)

        # POOL10/LUT_ARENA guard: base inside 0x33000000..0x331FEA00 rejected by translator (status == 2),
        # and a buffer starting below 0x33000000 whose span crosses into pool10 rejected by range guard (status == 3).
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, 0x93100000, stride, w, h, 3, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 2)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, 0x92FFF800, stride, w, h, 3, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 3)

        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, 16, 16, 16, 57, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 1)

        # 4. Exercise Stage 6 Q.MENU open/scroll/save + key-probe strip via IPC_CMD_STAGE6_STEP.
        fb_arm, fb_mn103 = 0x36400000, 0x16400000
        self.mu.mem_map(fb_arm, 0x200000)
        self.mu.mem_write(
            0x331FEC40,
            struct.pack("<10I", 0x4F534431, 0, 0, fb_mn103, 720 * 4, 0, 0, 720, 480, 1),
        )
        # Key-probe strip ("PROB" at mbox[11] with shell_active == 0)
        self.mu.mem_write(0x331FECC0, struct.pack("<12I", 0, 0x09, 1, 0x09, 0, 0, 0, 0, 0, 0, 0, 0x50524F42))
        self.assertEqual(self._call(ipc_dispatch, 10, 0), 1)
        # Open Q.MENU (shell_active == 1), scroll down (key 6), close via Q.MENU (key 0x25)
        self.mu.mem_write(0x331FECC0, struct.pack("<12I", 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))
        self.assertGreater(self._call(ipc_dispatch, 10, 0), 0)
        self.mu.mem_write(0x331FECC0, struct.pack("<12I", 1, 6, 1, 6, 0, 0, 0, 0, 0, 0, 0, 0))
        self.assertGreater(self._call(ipc_dispatch, 10, 0), 0)
        self.mu.mem_write(0x331FECC0, struct.pack("<12I", 1, 0x25, 2, 6, 0x25, 0, 0, 0, 0, 0, 0, 0))
        self.assertEqual(self._call(ipc_dispatch, 10, 0), 0)

        # 5. Exercise `format == 1` line-interleaved YUV 4:2:2 (full FX + DateStamp-only ROI strip),
        #    NV16 DateStamp-only ROI strip, RetroDither NV16 (`Mac1984Atkinson` & `GameBoy1998`),
        #    high-res `Trinitron` (`w >= 2048`) + `GrainTexture::Paper` hi-res spans (`w = 2880`),
        #    and hardware GIC IRQ mode `gm1_ipc_native_callback` (`*(0x002CF984) = 1` -> `iwup_tsk(1)`).
        # 5a. format == 1 full FX (`deinterleave_line_yuv422_in_place` + `reinterleave_line_yuv422_in_place`)
        fmt1_raw = raw_y + raw_uv
        self.mu.mem_write(y_arm, fmt1_raw)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 1, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertNotEqual(bytes(self.mu.mem_read(y_arm, len(fmt1_raw))), fmt1_raw)

        # 5b. DateStamp-only ROI strip on both separate-plane NV16 (`format == 3`) and `format == 1`
        cfg_stamp = bytearray(cfg)
        cfg_stamp[p0 + 12] = 0
        cfg_stamp[p0 + 13] = 0
        cfg_stamp[p0 + 14] = 0
        struct.pack_into("<H", cfg_stamp, p0 + 15, 0)
        cfg_stamp[p0 + 36] = 0
        cfg_stamp[p0 + 37] = 0xC0
        cfg_stamp[p0 + 33] = 1  # DateStampMode::Quartz90s only
        struct.pack_into("<I", cfg_stamp, 508, zlib.crc32(cfg_stamp[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(cfg_stamp))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
        self.mu.mem_write(y_arm, raw_y)
        self.mu.mem_write(uv_arm, raw_uv)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 3, 1, 0, 0, 0, 0, 0, uv_mn103, stride),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm + 56, 4))[0], 1 << 8)
        self.mu.mem_write(y_arm, fmt1_raw)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 1, 1, 0, 0, 0, 0, 0, 0, 0),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm + 56, 4))[0], 1 << 8)

        # 5c. RetroDither NV16 (`Mac1984Atkinson` = recipe 13, `GameBoy1998` = recipe 14)
        for recipe_idx in (13, 14):
            cfg_retro = bytearray(cfg_stamp)
            cfg_retro[16 + 0] = recipe_idx  # Slot 0 lut_index
            cfg_retro[p0 + 33] = 0
            struct.pack_into("<I", cfg_retro, 508, zlib.crc32(cfg_retro[:508]) & 0xFFFFFFFF)
            self.mu.mem_write(cfg_addr, bytes(cfg_retro))
            self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
            self.mu.mem_write(y_arm, raw_y)
            self.mu.mem_write(uv_arm, raw_uv)
            self.mu.mem_write(
                desc_arm,
                struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 3, 1, 0, 0, 0, 0, 0, uv_mn103, stride),
            )
            self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
            self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm + 56, 4))[0], 1 << 2)

        # 5d. High-res (`w = 2880, h = 64`) NV16 path: exercises `glitch_trinitron_hi_res_yuv`
        #     (`w >= 2048`) and `grade_nv16_row_hi_res_spans` (`scale_div = 4` even).
        hw, hh = 2880, 64
        hy_arm, huv_arm = 0x36600000, 0x36700000
        hy_mn, huv_mn = 0x16600000, 0x16700000
        self.mu.mem_map(hy_arm, 0x100000)
        self.mu.mem_map(huv_arm, 0x100000)
        self.mu.mem_write(hy_arm, bytes([128] * (hw * hh)))
        self.mu.mem_write(huv_arm, bytes([0] * (hw * hh)))
        cfg_hr = bytearray(cfg_stamp)
        cfg_hr[p0 + 33] = 0
        struct.pack_into("<H", cfg_hr, p0 + 15, 1 << 15)  # GlitchLayer::Trinitron
        struct.pack_into("<I", cfg_hr, 508, zlib.crc32(cfg_hr[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(cfg_hr))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
        stex_paper = bytearray(512)
        stex_paper[0:4] = b"STEX"
        stex_paper[4] = 1
        struct.pack_into("<H", stex_paper, 6, 96)
        stex_paper[8 + 0] = 6  # GrainTexture::Paper
        stex_paper[8 + 1] = 2  # GrainStrength::Strong
        struct.pack_into("<I", stex_paper, 508, zlib.crc32(stex_paper[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(stex_paper))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
        self.mu.mem_write(
            desc_arm,
            struct.pack("<14I", 0x59433531, hy_mn, hw, hw, hh, 3, 1, 0, 0, 0, 0, 0, huv_mn, hw),
        )
        self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)
        self.assertEqual(struct.unpack("<I", self.mu.mem_read(desc_arm + 56, 4))[0], (1 << 5) | (1 << 7))

        # Cover remaining GrainTexture variants (Pearl, DoubleCoat, Opal, Chrome, Velvet, Pushed) on 64x64
        struct.pack_into("<H", cfg_hr, p0 + 15, 0)
        struct.pack_into("<I", cfg_hr, 508, zlib.crc32(cfg_hr[:508]) & 0xFFFFFFFF)
        self.mu.mem_write(cfg_addr, bytes(cfg_hr))
        self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
        for tex_id in (1, 2, 3, 4, 5, 7):
            stex_paper[8 + 0] = tex_id
            struct.pack_into("<I", stex_paper, 508, zlib.crc32(stex_paper[:508]) & 0xFFFFFFFF)
            self.mu.mem_write(cfg_addr, bytes(stex_paper))
            self.assertEqual(self._call(load_cfg, cfg_addr, 512), 0)
            self.mu.mem_write(
                desc_arm,
                struct.pack("<14I", 0x59433531, y_mn103, stride, w, h, 3, 1, 0, 0, 0, 0, 0, uv_mn103, stride),
            )
            self.assertEqual(self._call(ipc_dispatch, 11, 0), 0)

        # 5e. Hardware GIC IRQ mode (`*(0x002CF984) = 1`): `gm1_ipc_native_callback` wakes Task 1 via `iwup_tsk(1)`
        ipc_native_cb = struct.unpack_from("<I", self.payload, 45 * 4)[0]
        pkt_addr = CALLER_BASE + 0x500
        self.mu.mem_write(pkt_addr, struct.pack("<III", 11, 0, 0))
        self.mu.mem_write(0x002CF984, struct.pack("<I", 1))
        self.assertEqual(self._call(ipc_native_cb, pkt_addr, 12), 0)
        self.mu.mem_write(0x002CF984, struct.pack("<I", 0))


if __name__ == "__main__":
    unittest.main()
