#!/usr/bin/env python3
"""1:1 Panasonic DMC-GM1 Dual-CPU Hardware Co-Simulator (GNU AM33-2 + Unicorn ARMv7-A).

Executes the REAL patched GM1 v1.1 `00_program` + `02_program2` hooks on GNU GDB 16.3's
official AM33-2 CPU simulator AND the REAL compiled `build/gm1-payload.bin` on Unicorn
ARMv7-A over shared SDRAM (`0xB31FB000..0xB3200000` <-> `0x331FB000..0x33200000`):

- Injects physical buttons through Panasonic's UNMODIFIED hardware GPIO button scanner
  (`0x4021580a` D-pad & `0x4021587f` MENU/SET, DISP, Q.MENU, Rear Dial CW/CCW).
- Steps Panasonic's stock VSYNC compositor (`0x7bd25f9a` draw + `0x7bd25fb3` swap) to verify
  zero stock-UI bleed and zero idle visual-snow framebuffer churn while GM-STORM1 is open.
- Unpacks ARMv7-A's live 2,284-byte 8-bank `9x9x9` hardware ISP LUT (`0x331FB000 + slot*0x900`)
  and composites ARMv7-A's live 16-bit Format 23 (`A8I8`) OSD plane into pixel-exact PNG frames.

Example:
    .venv/bin/python3 tools/cosim/gm1_cosim.py \\
        --style 1 --journey qmenu,down,down,set,right,right,disp --out build/cosim_out
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "patcher"))
import mn103_bridge  # type: ignore

SIM_BIN = ROOT / "build" / "toolchain" / "mn103-sim" / "gdb-mn10300-build" / "gm5-mn103-sim-rtos_aliases"
DECODED_DIR = ROOT / "build" / "gm1-v11-decoded"
PROG_BIN = DECODED_DIR / "00_program.decoded.bin"
PROG2_BIN = DECODED_DIR / "02_program2.decoded.bin"
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"

REG_D0, REG_D1, REG_D2, REG_D3 = 0, 1, 2, 3
REG_A0, REG_A1, REG_A2, REG_A3 = 4, 5, 6, 7
REG_SP, REG_PC = 8, 9

# Silicon-verified GM1 raw physical GPIO button scanner table (00_program.decoded.bin + live key probe):
# - D-pad (0x4021580a..0x40215836): a0 points to GPIO word; bits 0..3 -> keys 3..6 (0x0F000002)
# - Main buttons (0x4021587f..0x402158dd): (4,sp) points to GPIO word; bits -> keys 7(SET),9,10(DISP),14/15(Dial)
GPIO_BUTTONS: dict[str, tuple[str, int, int, int, int]] = {
    # name: (group, start_pc, end_pc, bitmask, expected_key)
    "left":     ("dpad", 0x4021580A, 0x40215836, 0x00000001, 3),
    "right":    ("dpad", 0x4021580A, 0x40215836, 0x00000002, 4),
    "up":       ("dpad", 0x4021580A, 0x40215836, 0x00000004, 5),
    "down":     ("dpad", 0x4021580A, 0x40215836, 0x00000008, 6),
    "set":      ("main", 0x4021587F, 0x4021588F, 0x00000010, 7),
    "disp":     ("main", 0x402158A1, 0x402158B3, 0x00000040, 9),
    "qmenu":    ("main", 0x4021588F, 0x402158A1, 0x00000080, 0x0A),  # Silicon-verified DISP. (0x0A) shell toggle
    "dial_ccw": ("main", 0x402158C8, 0x402158DD, 0x04000000, 14),
    "dial_cw":  ("main", 0x402158B3, 0x402158C8, 0x08000000, 15),
}

# Silicon-verified GM1 Format 23 (A8I8) CLUT palette entries (observed on physical GM1 LCD)
SILICON_CLUT_RGB: dict[int, tuple[int, int, int]] = {
    0x00: (148, 28, 32),    # dark red
    0x0F: (212, 216, 222),  # lightest grey
    0x1F: (128, 134, 144),  # mid grey
    0xB0: (255, 176, 40),   # warm amber / gold
    0xE0: (30, 32, 38),     # dark charcoal grey
    0xFF: (250, 252, 255),  # crisp white
}


def write_png_rgb24(path: Path, width: int, height: int, rgb: bytes) -> None:
    """Write an uncompressed-header, zlib-compressed RGB24 PNG using only Python stdlib."""
    assert len(rgb) == width * height * 3

    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    raw = bytearray()
    row_bytes = width * 3
    for y in range(height):
        raw.append(0)  # filter type 0 (None)
        raw.extend(rgb[y * row_bytes : (y + 1) * row_bytes])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), level=6))
        + chunk(b"IEND", b"")
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png)


def unpack_gm1_isp_lut_9x9x9(table_bytes: bytes) -> list[list[list[tuple[int, int, int]]]]:
    """Unpack a canonical 2,284-byte GM1 8-bank 9x9x9 ISP LUT into cube[y][cb][cr] = (y8, cb8, cr8)."""
    bank_counts = (125, 100, 100, 80, 100, 80, 80, 64)
    boundaries = (0, 4, 2, 1, 6, 5, 3, 7)

    def axis_indices(boundary: int, bank: int, bit: int) -> tuple[int, ...]:
        if boundary & bit:
            return (8,)
        return (1, 3, 5, 7) if (bank & bit) else (0, 2, 4, 6)

    cube = [[[(0, 128, 128) for _ in range(9)] for _ in range(9)] for _ in range(9)]
    cursor = 96
    for bank, count in enumerate(bank_counts):
        first_off = cursor
        packed_off = first_off + count + (count & 1)
        idx = 0
        for boundary in boundaries:
            if boundary & bank:
                continue
            for c0 in axis_indices(boundary, bank, 4):
                for c2 in axis_indices(boundary, bank, 2):
                    for c1 in axis_indices(boundary, bank, 1):
                        y6 = table_bytes[first_off + idx] & 0x3F
                        word = struct.unpack_from("<H", table_bytes, packed_off + idx * 2)[0]
                        cr6 = word & 0x3F
                        cb6 = (word >> 6) & 0x3F
                        cube[c0][c2][c1] = (y6 << 2, cb6 << 2, cr6 << 2)
                        idx += 1
        cursor = packed_off + count * 2
    return cube


def load_image_rgb(path: Path, width: int, height: int) -> bytes:
    """Load any JPEG/PNG photo resized to (width, height) RGB24 using macOS `sips` (zero pip deps)."""
    with tempfile.TemporaryDirectory(prefix="gm1-cosim-img-") as td:
        bmp_path = Path(td) / "scene.bmp"
        subprocess.run(
            ["sips", "-z", str(height), str(width), "-s", "format", "bmp", str(path), "--out", str(bmp_path)],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        raw = bmp_path.read_bytes()
    px_off = struct.unpack_from("<I", raw, 10)[0]
    w, h = struct.unpack_from("<ii", raw, 18)
    bpp = struct.unpack_from("<H", raw, 28)[0]
    if abs(w) != width or abs(h) != height or bpp not in (24, 32):
        raise ValueError(f"Unexpected BMP geometry {w}x{h}@{bpp}bpp from {path}")
    bytes_per_px = bpp // 8
    row_stride = (width * bytes_per_px + 3) & ~3
    top_down = h < 0
    out = bytearray(width * height * 3)
    for y in range(height):
        src_y = y if top_down else (height - 1 - y)
        row_off = px_off + src_y * row_stride
        dst_row = y * width * 3
        for x in range(width):
            p = row_off + x * bytes_per_px
            out[dst_row + x * 3] = raw[p + 2]
            out[dst_row + x * 3 + 1] = raw[p + 1]
            out[dst_row + x * 3 + 2] = raw[p]
    return bytes(out)


def make_synthetic_scene_rgb(width: int, height: int) -> bytes:
    """Generate a rich Macbeth-style live-view test scene (sky/foliage/skin/chart patches)."""
    buf = bytearray(width * height * 3)
    # 6 vibrant vertical color/skin/sky bands on the left live-view half + studio backdrop
    patches = [
        (115, 82, 68),   # dark skin
        (194, 150, 130), # light skin
        (98, 122, 157),  # blue sky
        (87, 108, 67),   # foliage
        (133, 128, 177), # blue flower
        (103, 189, 170), # bluish green
        (214, 126, 44),  # orange
        (193, 90, 99),   # moderate red
        (231, 199, 31),  # yellow
        (70, 148, 73),   # green
        (175, 54, 60),   # red
        (56, 61, 150),   # blue
    ]
    for y in range(height):
        row_off = y * width * 3
        v_grad = int(20 + (y * 180) / max(1, height - 1))
        for x in range(width):
            if 24 <= x < 336 and 60 <= y < 420:
                col = min(3, (x - 24) * 4 // 312)
                row = min(2, (y - 60) * 3 // 360)
                r, g, b = patches[row * 4 + col]
            else:
                r = min(255, int(v_grad * 0.65 + (x * 60) // width))
                g = min(255, int(v_grad * 0.85))
                b = min(255, int(220 - v_grad * 0.45))
            p = row_off + x * 3
            buf[p] = r
            buf[p + 1] = g
            buf[p + 2] = b
    return bytes(buf)


def grade_rgb_with_isp_lut(rgb: bytes, cube: list[list[list[tuple[int, int, int]]]]) -> bytes:
    """Apply GM1 9x9x9 hardware ISP LUT (nearest/trilinear in YCbCr) to an RGB24 scene."""
    out = bytearray(len(rgb))
    for i in range(0, len(rgb), 3):
        r, g, b = rgb[i], rgb[i + 1], rgb[i + 2]
        y8 = max(0, min(255, (306 * r + 601 * g + 117 * b + 512) >> 10))
        cb8 = max(0, min(255, (-173 * r - 339 * g + 512 * b + 131584) >> 10))
        cr8 = max(0, min(255, (512 * r - 429 * g - 83 * b + 131584) >> 10))
        yi = min(8, (y8 + 16) >> 5)
        cbi = min(8, (cb8 + 16) >> 5)
        cri = min(8, (cr8 + 16) >> 5)
        yo, cbo, cro = cube[yi][cbi][cri]
        cbs = cbo - 128
        crs = cro - 128
        out[i] = max(0, min(255, yo + ((1436 * crs + 512) >> 10)))
        out[i + 1] = max(0, min(255, yo - ((352 * cbs + 731 * crs + 512) >> 10)))
        out[i + 2] = max(0, min(255, yo + ((1815 * cbs + 512) >> 10)))
    return bytes(out)


def composite_a8i8_osd(bg_rgb: bytes, osd_bytes: bytes, w: int, h: int, bpp: int) -> tuple[bytes, set[int]]:
    """Composite ARMv7-A's live Format 23 (A8I8) or RGBA8888 OSD buffer over bg_rgb."""
    out = bytearray(bg_rgb)
    used_clut: set[int] = set()
    stride = w * bpp
    for y in range(h):
        for x in range(w):
            off = y * stride + x * bpp
            if bpp == 2:
                px = struct.unpack_from("<H", osd_bytes, off)[0]
                alpha = (px >> 8) & 0xFF
                idx = px & 0xFF
                if alpha == 0:
                    continue
                used_clut.add(idx)
                fg_r, fg_g, fg_b = SILICON_CLUT_RGB.get(idx, (255, 0, 255))
            else:
                # Silicon-verified GM1 32-bit OSD format (STORM1.DMP + STORM1_row440.DMP):
                # OpenVG VG_sRGBA_8888 u32 = (R<<24)|(G<<16)|(B<<8)|A -> LE bytes [A, B, G, R],
                # with 0x0000_0080 ([0x80, 0, 0, 0]) as hardware video-through transparency.
                alpha, b, g, r = osd_bytes[off : off + 4]
                if alpha == 0x80 and r == 0 and g == 0 and b == 0:
                    continue
                fg_r, fg_g, fg_b = r, g, b
            p = (y * w + x) * 3
            inv = 255 - alpha
            out[p] = (fg_r * alpha + out[p] * inv) // 255
            out[p + 1] = (fg_g * alpha + out[p + 1] * inv) // 255
            out[p + 2] = (fg_b * alpha + out[p + 2] * inv) // 255
    return bytes(out), used_clut


class CacheCoherencyMonitor:
    """Strict 32-byte Cortex-A9 L1 + UniPhier L2 cache-coherency checker for Unicorn ARMv7-A.

    Tracks two classes of real silicon coherency hazards across shared SDRAM
    (`0x331FB000..0x33200000` and live OSD plane `0x34300000..0x34500000`):
    1. `stale_for_arm`: 32B lines written by MN103 that ARM has NOT invalidated via `0x00030AC8`.
       Any ARM read from a stale line records an `arm_read_stale` violation.
    2. `dirty_for_dma`: 32B lines written by ARM that ARM has NOT cleaned+invalidated via `0x00030AF2`.
       Any MN103/LCD DMA read from a dirty line records a `dma_read_dirty` violation.
    """

    LINE = 32
    L2_LINE = 128  # Panasonic UniPhier SSC outer L2 (`0x612c0000`) masks bits [6:0] of start & size!
    TRACKED_RANGES = (
        (0x331FB000, 0x33200000),  # 6-recipe ISP banks, STORM1.CFG, OSD1, YC51, Stage 6 mbox, IPC reply
        (0x34300000, 0x34700000),  # Double-buffered LCD OSD planes (Buffer A 0x34300000 + Buffer B 0x34460000)
    )

    def __init__(self) -> None:
        self.stale_for_arm: set[int] = set()
        self.dirty_for_dma: set[int] = set()
        self.violations: list[dict] = []
        self.inv_count = 0
        self.cln_count = 0

    @classmethod
    def _lines(cls, addr: int, size: int) -> range:
        if size <= 0:
            return range(0, 0)
        start = addr & ~(cls.LINE - 1)
        end = (addr + size + cls.LINE - 1) & ~(cls.LINE - 1)
        return range(start, end, cls.LINE)

    @classmethod
    def _in_tracked(cls, addr: int) -> bool:
        return any(lo <= addr < hi for lo, hi in cls.TRACKED_RANGES)

    def mark_mn103_write(self, arm_addr: int, size: int) -> None:
        for line in self._lines(arm_addr, size):
            if self._in_tracked(line):
                self.stale_for_arm.add(line)

    def on_arm_invalidate(self, addr: int, size: int) -> None:
        self.inv_count += 1
        # Model Panasonic UniPhier SSC L2 hardware: bits [6:0] of 0x612c024c/0250 are masked to 0,
        # so any size < 128 B is a 0-byte no-op in outer L2!
        l2_addr = addr & ~(self.L2_LINE - 1)
        l2_size = size & ~(self.L2_LINE - 1)
        for line in self._lines(l2_addr, l2_size):
            self.stale_for_arm.discard(line)

    def on_arm_clean_invalidate(self, addr: int, size: int) -> None:
        self.cln_count += 1
        l2_addr = addr & ~(self.L2_LINE - 1)
        l2_size = size & ~(self.L2_LINE - 1)
        for line in self._lines(l2_addr, l2_size):
            self.dirty_for_dma.discard(line)
            self.stale_for_arm.discard(line)

    def on_arm_mem_access(self, is_write: bool, addr: int, size: int, pc: int) -> None:
        if not self._in_tracked(addr):
            return
        for line in self._lines(addr, size):
            if is_write:
                self.dirty_for_dma.add(line)
            elif line in self.stale_for_arm:
                self.violations.append(
                    {
                        "kind": "arm_read_stale",
                        "addr": f"0x{addr:08x}",
                        "line": f"0x{line:08x}",
                        "pc": f"0x{pc:08x}",
                    }
                )
                # Report once per stale line per MN103 write to avoid flooding
                self.stale_for_arm.discard(line)

    def check_dma_read(self, consumer: str, arm_addr: int, size: int) -> None:
        dirty = [line for line in self._lines(arm_addr, size) if line in self.dirty_for_dma]
        if dirty:
            self.violations.append(
                {
                    "kind": "dma_read_dirty",
                    "consumer": consumer,
                    "addr": f"0x{arm_addr:08x}",
                    "size": size,
                    "dirty_lines": len(dirty),
                    "first_dirty_line": f"0x{dirty[0]:08x}",
                }
            )


class Gm1DualCpuMachine:
    """Stateful 1:1 GM1 Dual-CPU Co-Simulator (GNU AM33-2 + Unicorn ARMv7-A)."""

    def __init__(self, width: int = 720, height: int = 480, bpp: int = 2) -> None:
        if not SIM_BIN.is_file():
            raise FileNotFoundError(f"Missing GNU AM33-2 simulator: {SIM_BIN}")
        if not PROG_BIN.is_file() or not PROG2_BIN.is_file() or not PAYLOAD_BIN.is_file():
            raise FileNotFoundError("Missing decoded GM1 firmware or build/gm1-payload.bin")

        self.w = width
        self.h = height
        self.bpp = bpp
        self.stride = width * bpp
        self.photo_style = 1
        self.fb_buffers_mn103 = (0x14300000, 0x14460000)
        self.active_fb_idx = 0
        self.active_fb_mn103 = self.fb_buffers_mn103[0]
        self.active_fb_arm = self.active_fb_mn103 + 0x20000000
        self._tmp = tempfile.TemporaryDirectory(prefix="gm1-dualcpu-")
        tmp = Path(self._tmp.name)

        # 1. Patch real 00_program + 02_program2 with Stage 3b + Stage 4b (draw/swap/flip) + Stage 6
        prog = bytearray(PROG_BIN.read_bytes()[:0x880000])
        prog2 = bytearray(PROG2_BIN.read_bytes())

        s3b_stub = mn103_bridge.encode_mn103_stage3b_photo_style_bridge()
        prog[mn103_bridge.MN103_BRIDGE_ADDR - 0x40000000 : mn103_bridge.MN103_BRIDGE_ADDR - 0x40000000 + len(s3b_stub)] = s3b_stub

        osd_stub = mn103_bridge.encode_mn103_stage4b_osd_hook()
        off_osd = mn103_bridge.MN103_STAGE4B_OSD_ADDR - 0x40000000
        prog[off_osd : off_osd + len(osd_stub)] = osd_stub
        for site, target in (
            (mn103_bridge.MN103_OSD_CALLER1_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR),
            (mn103_bridge.MN103_OSD_CALLER2_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_ENTRY2_OFF),
            (mn103_bridge.MN103_OSD_FLIP1_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP1_OFF),
            (mn103_bridge.MN103_OSD_FLIP2_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP2_OFF),
        ):
            off = site - 0x7BC00000
            prog2[off : off + 7] = mn103_bridge.encode_mn103_jmp7_nop2(site, target)
        for site, target in (
            (mn103_bridge.MN103_OSD_DRAW_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_DRAW_OFF),
            (mn103_bridge.MN103_OSD_SWAP_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_SWAP_OFF),
        ):
            off = site - 0x7BC00000
            prog2[off : off + 5] = mn103_bridge.encode_mn103_jmp5(site, target)

        s6_stub = mn103_bridge.encode_mn103_stage6_input_hook()
        off_s6 = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
        prog[off_s6 : off_s6 + len(s6_stub)] = s6_stub
        for site, target in (
            (mn103_bridge.MN103_KEY_SITE1, mn103_bridge.MN103_STAGE6_INPUT_ADDR),
        ):
            off = site - 0x40000000
            prog[off : off + 7] = mn103_bridge.encode_mn103_jmp5(site, target) + b"\xcb\xcb"
        # Entry 3: Live View shooting button dispatcher (0x40212957 -> 0x40830D80), as in build_fw.py
        lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
        if bytes(prog[lv_off : lv_off + 5]) != bytes.fromhex("cd5e0bf02c"):
            raise ValueError(f"Unexpected stock bytes at 0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}")
        prog[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_LIVE_KEYS_SITE,
            mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
        )

        self.prog_path = tmp / "00_program_stage6.bin"
        self.prog2_path = tmp / "02_program2_stage6.bin"
        self.prog_path.write_bytes(prog)
        self.prog2_path.write_bytes(prog2)

        # 2. Boot real compiled ARMv7-A gm1-payload.bin in Unicorn
        from unicorn import (
            UC_ARCH_ARM,
            UC_HOOK_CODE,
            UC_HOOK_MEM_READ,
            UC_HOOK_MEM_WRITE,
            UC_MEM_WRITE,
            UC_MODE_ARM,
            Uc,
        )
        from unicorn.arm_const import (
            UC_ARM_REG_C1_C0_2,
            UC_ARM_REG_FPEXC,
            UC_ARM_REG_LR,
            UC_ARM_REG_PC,
            UC_ARM_REG_R0,
            UC_ARM_REG_R1,
            UC_ARM_REG_SP,
        )

        self._regs = (UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_R1)
        self.cache = CacheCoherencyMonitor()
        payload = PAYLOAD_BIN.read_bytes()
        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        self.mu.mem_map(0x00000000, 0x00400000)
        self.mu.mem_map(0x33100000, 0x00100000)
        self.mu.mem_map(0x34300000, 0x00400000)
        self.mu.mem_map(0x00400000, 0x00020000)
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x002D2000, payload)
        self.mu.reg_write(UC_ARM_REG_C1_C0_2, 0x00F00000)
        self.mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)

        # Install strict Cortex-A9 L1 + UniPhier L2 cache-coherency hooks
        def _on_inv(uc: Uc, _addr: int, _sz: int, _ud: object) -> None:
            self.cache.on_arm_invalidate(uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1))

        def _on_cln(uc: Uc, _addr: int, _sz: int, _ud: object) -> None:
            self.cache.on_arm_clean_invalidate(uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1))

        def _on_mem(uc: Uc, access: int, addr: int, size: int, _val: int, _ud: object) -> None:
            self.cache.on_arm_mem_access(
                is_write=(access == UC_MEM_WRITE),
                addr=addr,
                size=size,
                pc=uc.reg_read(UC_ARM_REG_PC),
            )

        self.mu.hook_add(UC_HOOK_CODE, _on_inv, begin=0x00030AC8, end=0x00030AC8)
        self.mu.hook_add(UC_HOOK_CODE, _on_cln, begin=0x00030AF2, end=0x00030AF2)
        for lo, hi in CacheCoherencyMonitor.TRACKED_RANGES:
            self.mu.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, _on_mem, begin=lo, end=hi - 1)

        self._cold_start_fn = struct.unpack_from("<I", payload, 30 * 4)[0]
        self._ipc_dispatch_fn = struct.unpack_from("<I", payload, 44 * 4)[0]
        self._sentinel = 0x003FFFF0
        assert self.call_arm(self._cold_start_fn) == 0x53545231

        # 3. Publish live OSD1 descriptor via AM33-2 SetGfxDisplaySource
        self.publish_osd_descriptor()

    def close(self) -> None:
        self._tmp.cleanup()

    def call_arm(self, fn_addr: int, r0: int = 0, r1: int = 0) -> int:
        sp_reg, lr_reg, r0_reg, r1_reg = self._regs
        self.mu.reg_write(sp_reg, 0x0041F000)
        self.mu.reg_write(lr_reg, self._sentinel)
        self.mu.reg_write(r0_reg, r0)
        self.mu.reg_write(r1_reg, r1)
        self.mu.emu_start(fn_addr, self._sentinel)
        return self.mu.reg_read(r0_reg)

    def _run_am33(
        self,
        regs: dict[int, int],
        stops: dict[int, str],
        extra_mem: dict[int, bytes] | None = None,
        dumps: dict[str, tuple[int, int]] | None = None,
    ) -> tuple[dict, dict[str, bytes]]:
        with tempfile.TemporaryDirectory(prefix="gm1-am33-step-") as td:
            tmp = Path(td)
            # MN103 reads 0xB31FECC0..0xB31FED00 (shell_active + hud_focus) & 0xB31FEC40 (OSD1): check ARM flushed them!
            self.cache.check_dma_read("mn103_mbox", 0x331FECC0, 64)
            mbox = bytes(self.mu.mem_read(0x331FECC0, 64))
            osd1 = bytes(self.mu.mem_read(0x331FEC40, 40))
            lines = [
                "MAP 0x40000000 0x00880000",
                f"LOAD 0x40000000 {self.prog_path}",
                "MAP 0x7BC00000 0x00360000",
                f"LOAD 0x7BC00000 {self.prog2_path}",
                "MAP 0x70000000 0x01000000",
                "MAP 0xB31F0000 0x00010000",
                f"BYTES 0x70101252 {bytes([self.photo_style]).hex()}",
                f"BYTES 0x{mn103_bridge.MN103_STAGE4B_OSD_DESC:08x} {osd1.hex()}",
                f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {mbox.hex()}",
            ]
            for addr, data in (extra_mem or {}).items():
                lines.append(f"BYTES 0x{addr:08x} {data.hex()}")
            for idx, val in regs.items():
                lines.append(f"REG {idx} 0x{val:08x}")
            for pc_addr, label in stops.items():
                lines.append(f"STOP 0x{pc_addr:08x} {label}")
            lines.extend(["MODE fast", "BUDGET 20000", "RUN"])
            dump_paths: dict[str, Path] = {}
            for name, (addr, size) in (dumps or {}).items():
                dp = tmp / f"{name}.bin"
                dump_paths[name] = dp
                lines.append(f"DUMP 0x{addr:08x} 0x{size:x} {dp}")
            proto = tmp / "step.txt"
            proto.write_text("\n".join(lines) + "\n")
            out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
            res = json.loads(out.strip().splitlines()[-1])
            return res, {k: p.read_bytes() for k, p in dump_paths.items()}

    def publish_osd_descriptor(self) -> None:
        desc_addr = 0x700F1000
        desc_bytes = struct.pack("<8I", 0, 6, 0x14300000, self.stride, 0, 0, self.w, self.h)
        res, d = self._run_am33(
            {REG_A0: desc_addr, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_CALLER1_SITE},
            {mn103_bridge.MN103_AVIO_SET_GFX_SOURCE: "reached_avio", mn103_bridge.MN103_OSD_CALLER1_RETURN: "suppressed"},
            extra_mem={desc_addr: desc_bytes},
            dumps={"osd1": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 40)},
        )
        assert res["stop"] in ("reached_avio", "suppressed")
        self.mu.mem_write(0x331FEC40, d["osd1"])
        self.cache.mark_mn103_write(0x331FEC40, len(d["osd1"]))

    def publish_ae_telemetry(
        self,
        tv_apex: int = 0x0600,
        av_apex: int = 0x0300,
        sv_apex: int = 0x0600,
        ev_raw: int = 15,
        lens_av: int = 0,
        meter_thirds: int = 0,
    ) -> dict:
        """Execute Panasonic's real Stage 3b bridge (`0x40830000`) on AM33-2 with live MN103 AE/EV
        globals (`0x700fc710` TV, `0x700fc70e` AV, `0x700fc724` ISO/SV, `0x700fc718` M-mode meter,
        `0x70102afa` EV Comp `0..30`, `0x70101252` `photo_style`) and mirror into ARM."""
        parent = 0x700F4000
        ctx = 0x700F5000
        sp = 0x700F0000
        extra = {
            sp + 0x58: struct.pack("<I", ctx),
            ctx + 36: struct.pack("<I", parent),
            parent + 0xA88: struct.pack("<I", 1),
            parent + 0xAA4: struct.pack("<I", 1),
            parent + 0xA8C: struct.pack("<H", 0x0080),
            mn103_bridge.MN103_MBOX_REPLY: struct.pack("<II", 0, mn103_bridge.IPC_MAGIC_STR1),
            0x700FC70E: struct.pack("<HH", av_apex & 0xFFFF, tv_apex & 0xFFFF),
            0x700FC718: struct.pack("<h", meter_thirds),
            0x700FC724: struct.pack("<H", sv_apex & 0xFFFF),
            0x70264F00: struct.pack("<H", lens_av & 0xFFFF),
            0x70102AFA: bytes([ev_raw & 0xFF]),
        }
        # Start right after stock constructor tail + 0x8050 check (+42 bytes): executes full
        # ctx/STR1/parent validation, TV/AV/SV/EV/photo_style mirroring, and ISP bank selection!
        res, d = self._run_am33(
            {
                REG_SP: sp,
                REG_PC: mn103_bridge.MN103_BRIDGE_ADDR + 42,
            },
            {
                mn103_bridge.MN103_CONSTRUCTOR_TAIL_RETURN: "bridge_tail",
                mn103_bridge.MN103_NATIVE_BANKED_COPY: "bridge_apply_bank",
            },
            extra_mem=extra,
            dumps={"osd1_ae": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 64)},
        )
        self.mu.mem_write(0x331FEC40, d["osd1_ae"])
        self.cache.mark_mn103_write(0x331FEC40, len(d["osd1_ae"]))
        tv_av_w, sv_w, lav_w, ev_w = struct.unpack_from("<4I", d["osd1_ae"], 40)
        return {
            "stop": res["stop"],
            "photo_style": struct.unpack_from("<I", d["osd1_ae"], 36)[0],
            "tv_av": tv_av_w,
            "sv": sv_w,
            "lens_av": lav_w,
            "ev_encoded": ev_w,
        }

    def press_raw_key(self, key_code: int) -> dict:
        """Deliver a raw physical key code directly at `0x4014e707` (e.g. `0x08` Playback,
        `0x25` physical Q.MENU, `0`/`1` Shutter Half/Full) and run one ARM Stage 6 poll."""
        res, d = self._run_am33(
            {
                REG_D0: 0x0F000002,
                REG_D1: key_code,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {
                mn103_bridge.MN103_KEY_DISPATCH_TARGET: "stock_passthrough",
                mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed_by_gm_storm1",
            },
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 64)},
        )
        self.mu.mem_write(0x331FECC0, d["mbox"])
        self.cache.mark_mn103_write(0x331FECC0, len(d["mbox"]))
        arm_ret = self.call_arm(self._ipc_dispatch_fn, 10, 0)
        mbox_after = struct.unpack("<4I", bytes(self.mu.mem_read(0x331FECC0, 16)))
        return {
            "key_code": key_code,
            "am33_stop": res["stop"],
            "arm_drawn": arm_ret,
            "shell_active": mbox_after[0],
            "key_seq": mbox_after[2],
        }

    def load_storm1_cfg(self, cfg_bytes: bytes) -> int:
        self.mu.mem_write(0x331FEA00, cfg_bytes)
        self.cache.mark_mn103_write(0x331FEA00, len(cfg_bytes))
        return self.call_arm(self._ipc_dispatch_fn, 8, 0xB31FEA00)

    def press_gpio(self, button: str) -> dict:
        """Press a physical GM1 button via Panasonic's unmodified GPIO scanner (or 0x0F000003 cmd) on AM33-2."""
        group, start_pc, end_pc, mask, expected_key = GPIO_BUTTONS[button]
        sp_addr = 0x700F0000
        gpio_addr = 0x700F2000
        if group == "cmd3":
            regs = {REG_D0: 0x0F000003, REG_D1: mask, REG_A0: 0, REG_SP: sp_addr, REG_PC: start_pc}
            extra = None
        else:
            regs = {REG_SP: sp_addr, REG_PC: start_pc, REG_A0: gpio_addr}
            extra = {gpio_addr: struct.pack("<I", mask), sp_addr + 4: struct.pack("<I", gpio_addr)}

        res, d = self._run_am33(
            regs,
            {
                mn103_bridge.MN103_KEY_DISPATCH_TARGET: "stock_passthrough",
                end_pc: "swallowed_by_gm_storm1",
            },
            extra_mem=extra,
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 64)},
        )
        self.mu.mem_write(0x331FECC0, d["mbox"])
        self.cache.mark_mn103_write(0x331FECC0, len(d["mbox"]))
        arm_ret = self.call_arm(self._ipc_dispatch_fn, 10, 0)
        mbox_after = struct.unpack("<4I", bytes(self.mu.mem_read(0x331FECC0, 16)))
        return {
            "button": button,
            "expected_key": expected_key,
            "am33_stop": res["stop"],
            "arm_drawn": arm_ret,
            "shell_active": mbox_after[0],
            "key_seq": mbox_after[2],
            "active_bank_sha256": hashlib.sha256(self.read_isp_bank(max(0, self.photo_style - 1))).hexdigest()[:12],
        }

    def press_live_edge(self, edge_mask: int) -> dict:
        """Deliver one Live View button edge through stock `0x40212957` (Entry 3, `0x40830D80`).

        `edge_mask` is Panasonic's 32-bit edge bitmask at `*(a0 + 4)`: `0x01..0x08` D-pad,
        `0x10` MENU/SET, `0x40` DISP., `0x80` Q.MENU, `0x04000000`/`0x08000000` Rear Dial.
        Stops at the stock Live View dispatcher (`stock_live_dispatch`), the menu decoder
        (`menu_decoder`) or the return site (`swallowed_by_gm_storm1`), then runs one ARM poll."""
        btn_struct = 0x700F3000
        res, d = self._run_am33(
            {REG_A0: btn_struct, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_LIVE_KEYS_SITE},
            {
                mn103_bridge.MN103_LIVE_KEYS_TARGET: "stock_live_dispatch",
                mn103_bridge.MN103_MENU_KEYS_TARGET: "menu_decoder",
                mn103_bridge.MN103_LIVE_KEYS_RETURN: "swallowed_by_gm_storm1",
                mn103_bridge.MN103_HW_DIAL_DISPATCH: "hw_dial_dispatch",
                mn103_bridge.MN103_HW_ISO_NEXT: "hw_iso_next",
                mn103_bridge.MN103_HW_ISO_PREV: "hw_iso_prev",
            },
            extra_mem={btn_struct: struct.pack("<II", 0, edge_mask)},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 64)},
        )
        self.mu.mem_write(0x331FECC0, d["mbox"])
        self.cache.mark_mn103_write(0x331FECC0, len(d["mbox"]))
        arm_ret = self.call_arm(self._ipc_dispatch_fn, 10, 0)
        mbox_after = struct.unpack("<4I", bytes(self.mu.mem_read(0x331FECC0, 16)))
        hud_focus = struct.unpack("<I", bytes(self.mu.mem_read(0x331FECF0, 4)))[0]
        return {
            "edge_mask": edge_mask,
            "am33_stop": res["stop"],
            "am33_regs": res.get("registers", []),
            "arm_drawn": arm_ret,
            "shell_active": mbox_after[0],
            "key_seq": mbox_after[2],
            "hud_focus": hud_focus,
        }

    def tick_vsync_idle(self) -> dict:
        """Run stock AM33-2 draw + swap gates AND 1 idle ARM tick, verifying zero framebuffer mutation."""
        fb_before = self.read_osd_fb()
        res_draw, _ = self._run_am33(
            {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_DRAW_SITE},
            {mn103_bridge.MN103_OSD_DRAW_TARGET: "stock_draw", mn103_bridge.MN103_OSD_DRAW_RETURN: "suppressed"},
        )
        res_swap, _ = self._run_am33(
            {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_SWAP_SITE},
            {mn103_bridge.MN103_OSD_SWAP_TARGET: "stock_swap", mn103_bridge.MN103_OSD_SWAP_RETURN: "suppressed"},
        )
        arm_ret = self.call_arm(self._ipc_dispatch_fn, 10, 0)
        fb_after = self.read_osd_fb()
        return {
            "draw_stop": res_draw["stop"],
            "swap_stop": res_swap["stop"],
            "arm_ret": arm_ret,
            "fb_unchanged": fb_after == fb_before,
        }

    def flip_stock_osd_buffer(self, plane: int = 6) -> dict:
        """Execute Panasonic's real `0x7bd26e9f` (`AVIO_PLANE_ChangeGfxDisplayAddress`) flip hook on AM33-2.

        - When `shell_active == 0` and `plane == 6`: toggles between Buffer A (`0x14300000`) and
          Buffer B (`0x14460000`), mirroring real GM1 double-buffering (`0x117C0000` / `0x11920000`).
        - When `shell_active == 1`: must suppress the flip so the active front buffer stays pinned.
        """
        next_idx = 1 - self.active_fb_idx
        next_mn103 = self.fb_buffers_mn103[next_idx]
        res, d = self._run_am33(
            {
                REG_D0: 0,
                REG_D1: plane,
                REG_A1: next_mn103,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_OSD_FLIP1_SITE,
            },
            {
                mn103_bridge.MN103_AVIO_CHANGE_GFX_ADDR: "flipped",
                mn103_bridge.MN103_OSD_FLIP1_RETURN: "suppressed",
            },
            dumps={"osd1": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 40)},
        )
        self.mu.mem_write(0x331FEC40, d["osd1"])
        self.cache.mark_mn103_write(0x331FEC40, len(d["osd1"]))
        if res["stop"] == "flipped" and plane == 6:
            self.active_fb_idx = next_idx
            self.active_fb_mn103 = next_mn103
            self.active_fb_arm = next_mn103 + 0x20000000
        osd_src = struct.unpack_from("<I", d["osd1"], 12)[0]
        return {
            "stop": res["stop"],
            "plane": plane,
            "active_fb_mn103": f"0x{self.active_fb_mn103:08x}",
            "osd1_src_addr": f"0x{osd_src:08x}",
        }

    def press_and_release_gpio(self, button: str) -> dict:
        """Press (`state=0`) AND release (`state=2`, `0x0002_xxxx`) a physical button on AM33-2,
        proving release events are swallowed without clobbering `key_code` or advancing `key_seq`."""
        info = self.press_gpio(button)
        group, _, _, _, expected_key = GPIO_BUTTONS[button]
        if group == "cmd3":
            # 0x0F000003 logical UI commands (Q.MENU=0x25) are one-shot (no state=2 release packet)
            info["release_stop"] = "swallowed_by_gm_storm1"
            info["key_seq_after_release"] = info["key_seq"]
            return info
        res_rel, d_rel = self._run_am33(
            {
                REG_D0: 0x0F000002,
                REG_D1: (2 << 16) | expected_key,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {
                mn103_bridge.MN103_KEY_DISPATCH_TARGET: "stock_passthrough",
                mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed_by_gm_storm1",
            },
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 64)},
        )
        self.mu.mem_write(0x331FECC0, d_rel["mbox"])
        self.cache.mark_mn103_write(0x331FECC0, len(d_rel["mbox"]))
        self.call_arm(self._ipc_dispatch_fn, 10, 0)
        mbox_after = struct.unpack("<4I", bytes(self.mu.mem_read(0x331FECC0, 16)))
        info["release_stop"] = res_rel["stop"]
        info["key_seq_after_release"] = mbox_after[2]
        return info

    def advance_idle_ticks(self, ticks: int = 16) -> None:
        """Advance ARM's 100 Hz Stage 6 poll loop by `ticks` idle frames (drives 150 ms debounced bake)."""
        for _ in range(ticks):
            self.call_arm(self._ipc_dispatch_fn, 10, 0)

    def read_osd_fb(self) -> bytes:
        self.cache.check_dma_read("lcdif_osd_dma", self.active_fb_arm, self.h * self.stride)
        return bytes(self.mu.mem_read(self.active_fb_arm, self.h * self.stride))

    def read_isp_bank(self, slot_idx: int) -> bytes:
        addr = 0x331FB000 + slot_idx * 0x900
        self.cache.check_dma_read(f"isp_lut_bank_{slot_idx}", addr, 2284)
        return bytes(self.mu.mem_read(addr, 2284))

    def render_frame_png(self, out_path: Path, base_scene_rgb: bytes) -> list[str]:
        if 1 <= self.photo_style <= 6:
            cube = unpack_gm1_isp_lut_9x9x9(self.read_isp_bank(self.photo_style - 1))
            graded = grade_rgb_with_isp_lut(base_scene_rgb, cube)
        else:
            graded = base_scene_rgb
        comp, used_clut = composite_a8i8_osd(graded, self.read_osd_fb(), self.w, self.h, self.bpp)
        write_png_rgb24(out_path, self.w, self.h, comp)
        return sorted(f"0x{c:02x}" for c in used_clut)


def main() -> int:
    parser = argparse.ArgumentParser(description="1:1 GM1 Dual-CPU Hardware Co-Simulator")
    parser.add_argument("--style", type=int, default=1, choices=range(0, 7))
    parser.add_argument("--bpp", type=int, default=4, choices=(2, 4))
    parser.add_argument(
        "--image",
        type=Path,
        default=None,
        help="Optional real JPEG/PNG photo (e.g. tests/testImage.jpeg) to unify with gm1-sim visual previews",
    )
    parser.add_argument(
        "--journey",
        type=str,
        default="qmenu,down,down,set,right,right,disp",
        help="Comma-separated physical buttons (qmenu,up,down,left,right,set,disp,dial_cw,dial_ccw)",
    )
    parser.add_argument("--out", type=Path, default=ROOT / "build" / "cosim_out")
    args = parser.parse_args()

    mach = Gm1DualCpuMachine(bpp=args.bpp)
    try:
        mach.photo_style = args.style
        mach.publish_osd_descriptor()
        scene = (
            load_image_rgb(args.image, mach.w, mach.h)
            if args.image is not None and args.image.is_file()
            else make_synthetic_scene_rgb(mach.w, mach.h)
        )
        args.out.mkdir(parents=True, exist_ok=True)

        steps_log: list[dict] = []
        clut0 = mach.render_frame_png(args.out / "frame_00_live.png", scene)
        steps_log.append({"step": 0, "action": "boot_live", "clut": clut0})

        buttons = [b.strip().lower() for b in args.journey.split(",") if b.strip()]
        for i, btn in enumerate(buttons, 1):
            info = mach.press_gpio(btn)
            idle = mach.tick_vsync_idle()
            clut = mach.render_frame_png(args.out / f"frame_{i:02d}_{btn}.png", scene)
            entry = {"step": i, **info, "idle_check": idle, "clut": clut}
            steps_log.append(entry)
            print(
                f"[{i:02d}] {btn:8s} -> AM33={info['am33_stop']:22s} "
                f"shell={info['shell_active']} drawn={info['arm_drawn']:6d} "
                f"bank={info['active_bank_sha256']} idle_ok={idle['fb_unchanged']} "
                f"draw={idle['draw_stop']} clut={clut}"
            )

        (args.out / "summary.json").write_text(json.dumps(steps_log, indent=2) + "\n")
        print(
            f"Wrote {len(steps_log)} pixel-exact frames + summary.json to {args.out} "
            f"(cache: inv={mach.cache.inv_count}, cln={mach.cache.cln_count}, violations={len(mach.cache.violations)})"
        )
        if mach.cache.violations:
            print("CACHE COHERENCY VIOLATIONS:", json.dumps(mach.cache.violations, indent=2))
            return 1
    finally:
        mach.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
