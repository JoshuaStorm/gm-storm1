#!/usr/bin/env python3
"""ARMv7-A Unicorn instruction-count & realistic GM1 latency-budget profiler.

Executes compiled `build/gm1-payload.bin` hooks under Unicorn (`UC_ARCH_ARM`, `UC_MODE_ARM`),
counts exact ARMv7-A instructions and `DCCMVAC` cache-line cleans, and projects realistic
execution time on DMC-GM1 hardware (conservative 150 MIPS vs. optimistic 320 MIPS + 40 ns/line
DCCMVAC drain overhead).
"""
from __future__ import annotations

import argparse
import ctypes
import hashlib
import tempfile
from datetime import datetime
from pathlib import Path
import struct
import subprocess
import sys

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_ARM, UC_HOOK_BLOCK, UC_HOOK_CODE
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

ROOT = Path(__file__).resolve().parents[1]
PAYLOAD_BIN = ROOT / "build" / "gm1-payload.bin"
DEFAULT_LOG = ROOT / "notes" / "PERF_LOG.md"

CODE_BASE = 0x002D2000
CODE_SIZE = 0x00070000
ARENA_BASE = 0x33100000
CALLER_BASE = 0x15000000  # separate RTOS stack and caller-owned buffers
ARENA_SIZE = 0x00100000
OSD_FB_BASE = 0x14000000
OSD_FB_SIZE = 0x00200000
SENTINEL_LR = 0x0033FFF8

MOCK_SHAPER_ADDR = CALLER_BASE + 0x80000
MOCK_RESIDUAL_ADDR = CALLER_BASE + 0x90000
MOCK_YUYV_ADDR = CALLER_BASE + 0xA0000

INSN_DCCMVAC_MASK = 0xFFFF0FFF
INSN_DCCMVAC_VAL = 0xEE070F3A

# Hardware latency projection model for Panasonic DMC-GM1 ARMv7-A coprocessor
MIPS_CONSERVATIVE = 150.0  # ~250 MHz @ 0.6 IPC
MIPS_OPTIMISTIC = 320.0    # ~400 MHz @ 0.8 IPC
DCCMVAC_NS_PER_LINE = 40.0

GM1_STILL_16MP_PIXELS = 4592 * 3448  # 15,833,216 px
GM1_OSD_PIXELS = 720 * 480           # 345,600 px


def estimate_ms(insns: int, dccmvac_lines: int = 0) -> tuple[float, float]:
    cache_ms = (dccmvac_lines * DCCMVAC_NS_PER_LINE) / 1e6
    ms_cons = (insns / (MIPS_CONSERVATIVE * 1e3)) + cache_ms
    ms_opt = (insns / (MIPS_OPTIMISTIC * 1e3)) + cache_ms * 0.5
    return ms_cons, ms_opt


def native_counter():
    """Compile a temporary A32 block counter. No guest code is modified."""
    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "blocks.so"
        source = Path(__file__).with_name("count_blocks.c")
        subprocess.run(["cc", "-shared", "-fPIC", "-O2", str(source), "-o", str(lib)], check=True)
        return ctypes.CDLL(str(lib))


class ArmProfiler:
    def __init__(self, payload_path: Path = PAYLOAD_BIN, *, native_counter=None) -> None:
        if not payload_path.is_file():
            raise FileNotFoundError(f"Missing {payload_path}; build gm1-payload first")
        self.payload = payload_path.read_bytes()
        header_words = struct.unpack_from("<16I", self.payload, 0)
        if header_words[0] != 0x53545231:
            raise ValueError("Invalid GM1_DISPATCH magic")
        (
            self.magic,
            self.fn_entry,
            self.fn_clean_dcache,
            self.fn_upload_isp,
            self.fn_on_input,
            self.fn_render_osd,
            self.fn_process_yuv,
            self.fn_slider_rebake,
            self.fn_apply_grain,
            self.fn_slider_preview_10,
            _fn_hook_touch,
            _fn_hook_jpeg,
            self.fn_apply_mode_b17,
            self.fn_apply_halation,
            self.fn_apply_light_leak,
            self.fn_apply_glitch_rack,
        ) = header_words

        self.mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        # Enable VFP/NEON (CP10/CP11 in CPACR + FPEXC.EN), matching Cortex-A9 RTOS state
        self.mu.reg_write(UC_ARM_REG_C1_C0_2, self.mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        self.mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        self.mu.mem_map(CODE_BASE, CODE_SIZE)
        self.mu.mem_map(ARENA_BASE, ARENA_SIZE)
        # Stub Panasonic stock UniPhier L1+L2 invalidate (0x00030ac8) & clean-invalidate (0x00030af2).
        self.mu.mem_map(0x00030000, 0x1000)
        self.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        self.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        self.mu.mem_map(CALLER_BASE, ARENA_SIZE)
        self.mu.mem_map(OSD_FB_BASE, OSD_FB_SIZE)
        self.mu.mem_write(CODE_BASE, self.payload)

        self._insns = 0
        self._dccmvac = 0

        def hook_block(_uc: Uc, _address: int, size: int, _ud: object) -> None:
            # All code in gm1-payload.bin is 32-bit ARM mode (4 bytes/insn).
            self._insns += size // 4

        self.native = None
        if native_counter is None:
            self.mu.hook_add(UC_HOOK_BLOCK, hook_block)
        else:
            from unicorn.unicorn_py3.unicorn import uclib
            self.native = ctypes.c_uint64()
            hook = ctypes.c_size_t()
            self.counter_library = native_counter
            status = uclib.uc_hook_add(self.mu._uch, ctypes.byref(hook), UC_HOOK_BLOCK,
                                       native_counter.count_blocks, ctypes.byref(self.native), 1, 0)
            if status:
                raise RuntimeError(f"Unicorn block hook failed: {status}")

    def profile_call(
        self,
        fn_addr: int,
        r0: int = 0,
        r1: int = 0,
        r2: int = 0,
        r3: int = 0,
        arg4: int = 0,
        count_dccmvac: bool = False,
    ) -> tuple[int, int, int]:
        self._insns = 0
        if self.native is not None:
            self.native.value = 0
        self._dccmvac = 0
        code_hook = None
        if count_dccmvac:
            def hook_code(uc: Uc, address: int, size: int, _ud: object) -> None:
                if size == 4:
                    word = struct.unpack("<I", uc.mem_read(address, 4))[0]
                    if (word & INSN_DCCMVAC_MASK) == (INSN_DCCMVAC_VAL & INSN_DCCMVAC_MASK):
                        self._dccmvac += 1
            code_hook = self.mu.hook_add(UC_HOOK_CODE, hook_code)
        sp = CALLER_BASE + ARENA_SIZE - 0x100
        self.mu.mem_write(sp, struct.pack("<I", arg4 & 0xFFFFFFFF))
        self.mu.reg_write(UC_ARM_REG_SP, sp)
        self.mu.reg_write(UC_ARM_REG_LR, SENTINEL_LR)
        self.mu.reg_write(UC_ARM_REG_R0, r0)
        self.mu.reg_write(UC_ARM_REG_R1, r1)
        self.mu.reg_write(UC_ARM_REG_R2, r2)
        self.mu.reg_write(UC_ARM_REG_R3, r3)
        self.mu.emu_start(fn_addr, SENTINEL_LR)
        if code_hook is not None:
            self.mu.hook_del(code_hook)
        ret = int(self.mu.reg_read(UC_ARM_REG_R0))
        return ret, self.native.value if self.native is not None else self._insns, self._dccmvac


def live_preview_benchmarks(payload_path: Path) -> list[dict]:
    """Time full gm1_live_frame transactions with and without the PEAK overlay."""
    prof = ArmProfiler(payload_path, native_counter=native_counter())
    cold, live = struct.unpack_from("<2I", prof.payload, 30 * 4)
    assert prof.profile_call(cold)[0] == prof.magic
    desc, frame, overlay = 0x34000000, 0x34001000, 0x34180000
    prof.mu.mem_map(desc, 0x300000)
    source = hashlib.shake_256(b"preview").digest(GM1_OSD_PIXELS * 2)
    prof.mu.mem_write(frame, source)
    size = GM1_OSD_PIXELS * 4

    # Hook only A32 cache-clean sites. Tracing every instruction in a full
    # preview frame would make this prohibitively slow for autoresearch.
    lines = 0

    def clean(_uc, _address, _size, _data):
        nonlocal lines
        lines += 1

    for offset in range(0, len(prof.payload) - 3, 4):
        word = struct.unpack_from("<I", prof.payload, offset)[0]
        if word & INSN_DCCMVAC_MASK == INSN_DCCMVAC_VAL:
            pc = CODE_BASE + offset
            prof.mu.hook_add(UC_HOOK_CODE, clean, begin=pc, end=pc)
    prof.mu.ctl_remove_cache(CODE_BASE, CODE_BASE + CODE_SIZE)

    results = []
    for name, event, x, y in (("hud", -1, 0, 0), ("peaking", 3, 540, 22)):
        prof.mu.mem_write(overlay, bytes([83]) * size)
        prof.mu.mem_write(desc, struct.pack(
            "<5I4s10I2i", frame, len(source), 720, 480, 1440, b"YUYV", 1,
            overlay, size, 250, 800, 0, 80, 120, 0, event & 0xffffffff, x, y,
        ))
        lines = 0
        rc, count, _ = prof.profile_call(live, desc)
        assert rc < 0xfffffffe and not (rc & 1)
        assert prof.mu.mem_read(frame, len(source)) == source
        slow, fast = estimate_ms(count, lines)
        results.append({
            "name": f"live_{name}_720x480",
            "insns": count,
            "cleans": lines,
            "sha256": hashlib.sha256(prof.mu.mem_read(overlay, size)).hexdigest(),
            "ms_cons": slow,
            "ms_opt": fast,
            "value": f"{count:,} insns ({lines:,} DCCMVAC) | est {fast:.2f}-{slow:.2f} ms",
        })
    return results


def run_all_benchmarks(payload_path: Path = PAYLOAD_BIN) -> list[dict]:
    prof = ArmProfiler(payload_path, native_counter=native_counter())
    metrics: list[dict] = []

    metrics.append({
        "name": "payload_size_bytes",
        "value": f"{len(prof.payload)} B ({len(prof.payload) * 100.0 / (440 * 1024):.2f}% of 440 KiB cave)",
        "bytes": len(prof.payload),
        "insns": 0,
        "ms_cons": 0.0,
        "ms_opt": 0.0,
    })

    # 1. Boot init
    rc, insns, _ = prof.profile_call(prof.fn_entry)
    assert rc == 0x53545231
    mc, mo = estimate_ms(insns)
    metrics.append({
        "name": "workflow_boot_init",
        "value": f"{insns:,} insns | est {mo:.2f}-{mc:.2f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 2. Direct ISO button + rear dial tick
    _, i1, _ = prof.profile_call(prof.fn_on_input, 0, 0, 0)
    _, i2, _ = prof.profile_call(prof.fn_on_input, 2, 1, 0)
    insns = i1 + i2
    mc, mo = estimate_ms(insns)
    metrics.append({
        "name": "workflow_1btn_iso_dial_tick",
        "value": f"{insns:,} insns | est {mo:.4f}-{mc:.4f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 3. Full 720x480 LiveViewHud OSD render + dirty-row DCCMVAC
    drawn, insns, dcc_lines = prof.profile_call(
        prof.fn_render_osd, OSD_FB_BASE, count_dccmvac=True
    )
    assert drawn > 50_000
    mc, mo = estimate_ms(insns, dcc_lines)
    metrics.append({
        "name": "workflow_hud_render_720x480",
        "value": f"{insns:,} insns ({drawn:,} px, {dcc_lines:,} DCCMVAC) | est {mo:.2f}-{mc:.2f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 4. ISP 1D shaper + 10x10x10 residual upload + DCCMVAC
    rc, insns, dcc = prof.profile_call(
        prof.fn_upload_isp, MOCK_SHAPER_ADDR, MOCK_RESIDUAL_ADDR, count_dccmvac=True
    )
    assert rc == 0
    mc, mo = estimate_ms(insns, dcc)
    metrics.append({
        "name": "workflow_isp_lut_upload_10x10x10",
        "value": f"{insns:,} insns ({dcc} DCCMVAC) | est {mo:.3f}-{mc:.3f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 5a. Fast incremental 10^3-only slider preview (< 1 ms target)
    rc, insns, _ = prof.profile_call(
        prof.fn_slider_preview_10, MOCK_SHAPER_ADDR, MOCK_RESIDUAL_ADDR, 80, 15
    )
    assert rc == 0
    mc, mo = estimate_ms(insns, 236)
    metrics.append({
        "name": "workflow_slider_preview_10_fast",
        "value": f"{insns:,} insns | est {mo:.3f}-{mc:.3f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 5b. Full LUT Editor slider tick: full 33^3 bake + HybridIsp solve + ISP upload
    rc, insns, _ = prof.profile_call(
        prof.fn_slider_rebake, MOCK_SHAPER_ADDR, MOCK_RESIDUAL_ADDR, 80, 15
    )
    assert rc == 0
    mc, mo = estimate_ms(insns, 236)
    metrics.append({
        "name": "workflow_slider_rebake_33_and_solve",
        "value": f"{insns:,} insns | est {mo:.2f}-{mc:.2f} ms",
        "insns": insns,
        "ms_cons": mc,
        "ms_opt": mo,
    })

    # 6. ModeB_SoftwareNeon capture YUYV tile (preview uses ModeA ISP) -> extrapolated to 720x480 & 16MP still
    tile_px = 1024
    tile_bytes = tile_px * 2
    tile = bytes([(i * 37) & 0xFF for i in range(tile_bytes)])
    prof.mu.mem_write(MOCK_YUYV_ADDR, tile)
    rc, insns, _ = prof.profile_call(prof.fn_process_yuv, MOCK_YUYV_ADDR, tile_bytes)
    assert rc == 0
    insns_per_px = insns / tile_px

    live_insns = int(insns_per_px * GM1_OSD_PIXELS)
    live_mc, live_mo = estimate_ms(live_insns, (GM1_OSD_PIXELS * 2) // 32)
    metrics.append({
        "name": "workflow_mode_b_yuyv_720x480_est",
        "value": f"{insns_per_px:.1f} insns/px ({live_insns:,} insns) | est {live_mo:.1f}-{live_mc:.1f} ms",
        "insns": live_insns,
        "ms_cons": live_mc,
        "ms_opt": live_mo,
    })

    still_insns = int(insns_per_px * GM1_STILL_16MP_PIXELS)
    still_mc, still_mo = estimate_ms(still_insns, (GM1_STILL_16MP_PIXELS * 2) // 32)
    metrics.append({
        "name": "workflow_mode_b_still_16mp_est",
        "value": f"{insns_per_px:.1f} insns/px ({still_insns:,} insns) | est {still_mo:.0f}-{still_mc:.0f} ms",
        "insns": still_insns,
        "ms_cons": still_mc,
        "ms_opt": still_mo,
    })

    # 7. Fuji-style film grain simulation benchmarks (differential 128x32 vs 128x64 separates
    #    one-time per-frame tile setup from exact per-pixel NEON throughput for 720x480 & 16MP)
    gw, gh_lo, gh_hi = 128, 32, 64
    g_bytes = gw * gh_hi * 2
    g_tile = bytes([128] * g_bytes)
    grain_cases = [
        ("fast_hash_small", 1, 2, 0),
        ("fast_hash_large", 1, 2, 1),
        ("organic_halide_small", 2, 2, 0),
        ("organic_halide_large", 2, 2, 1),
        ("blue_noise_small", 3, 2, 0),
        ("blue_noise_large", 3, 2, 1),
        ("halide_coprime_small", 4, 2, 0),
        ("halide_coprime_large", 4, 2, 1),
        ("color_dye_cloud_small", 5, 2, 0),
        ("color_dye_cloud_large", 5, 2, 1),
        ("tabular_tgrain_large", 6, 2, 1),
        ("print_scan_grain_large", 7, 2, 1),
        ("fuji_xtrans_small", 8, 2, 0),
        ("fuji_xtrans_large", 8, 2, 1),
        ("poisson_boolean_large", 9, 2, 1),
        ("aniso_gabor_large", 10, 2, 1),
        ("tripack_cmy_large", 11, 2, 1),
    ]
    for g_name, algo, strength, size in grain_cases:
        packed_cfg = (algo & 0xFF) | ((strength & 0xFF) << 8) | ((size & 0xFF) << 16) | (0x42 << 24)
        # Warm static grain-tile cache once (steady-state live-view / burst capture path)
        prof.mu.mem_write(MOCK_YUYV_ADDR, g_tile)
        rc0, _, _ = prof.profile_call(prof.fn_apply_grain, MOCK_YUYV_ADDR, gw, 8, packed_cfg)
        assert rc0 == 0
        prof.mu.mem_write(MOCK_YUYV_ADDR, g_tile)
        rc1, insns_lo, _ = prof.profile_call(prof.fn_apply_grain, MOCK_YUYV_ADDR, gw, gh_lo, packed_cfg)
        assert rc1 == 0
        prof.mu.mem_write(MOCK_YUYV_ADDR, g_tile)
        rc2, insns_hi, _ = prof.profile_call(prof.fn_apply_grain, MOCK_YUYV_ADDR, gw, gh_hi, packed_cfg)
        assert rc2 == 0
        ipp = (insns_hi - insns_lo) / (gw * (gh_hi - gh_lo))
        setup = max(0, 2 * insns_lo - insns_hi)
        live_i = int(setup + ipp * GM1_OSD_PIXELS)
        still_i = int(setup + ipp * GM1_STILL_16MP_PIXELS)
        l_mc, l_mo = estimate_ms(live_i, (GM1_OSD_PIXELS * 2) // 32)
        s_mc, s_mo = estimate_ms(still_i, (GM1_STILL_16MP_PIXELS * 2) // 32)
        metrics.append({
            "name": f"grain_{g_name}",
            "value": (
                f"{ipp:.1f} insns/px | 720x480: {l_mo:.1f}-{l_mc:.1f} ms | "
                f"16MP: {s_mo:.0f}-{s_mc:.0f} ms"
            ),
            "insns": live_i,
            "ms_cons": l_mc,
            "ms_opt": l_mo,
        })

    # 8. New Creative FX & 17^3 L1-Cache LUT hooks (per-pixel throughput extrapolated to 720x480)
    prof.mu.mem_write(MOCK_YUYV_ADDR, tile)
    rc, cold_17, _ = prof.profile_call(prof.fn_apply_mode_b17, MOCK_YUYV_ADDR, tile_bytes)
    assert rc == 0
    prof.mu.mem_write(MOCK_YUYV_ADDR, tile)
    rc, insns_17, _ = prof.profile_call(prof.fn_apply_mode_b17, MOCK_YUYV_ADDR, tile_bytes)
    assert rc == 0
    # Compare two warm calls. Only the first call builds the table.
    tile2_px = 2048
    tile2 = bytes([(i * 37) & 0xFF for i in range(tile2_px * 2)])
    prof.mu.mem_write(MOCK_YUYV_ADDR, tile2)
    rc2, insns_17_2, _ = prof.profile_call(prof.fn_apply_mode_b17, MOCK_YUYV_ADDR, tile2_px * 2)
    assert rc2 == 0
    if not (cold_17 > insns_17 and insns_17_2 > insns_17):
        raise ValueError("unexpected 17³ cache or tile scaling")
    ipp_17 = (insns_17_2 - insns_17) / (tile2_px - tile_px)
    live_17 = int(ipp_17 * GM1_OSD_PIXELS)
    still_17 = int(ipp_17 * GM1_STILL_16MP_PIXELS)
    l17_mc, l17_mo = estimate_ms(live_17, (GM1_OSD_PIXELS * 2) // 32)
    s17_mc, s17_mo = estimate_ms(still_17, (GM1_STILL_16MP_PIXELS * 2) // 32)
    metrics.append({
        "name": "workflow_mode_b17_l1_est",
        "value": (
            f"{ipp_17:.1f} insns/px | 720x480: {l17_mo:.1f}-{l17_mc:.1f} ms | "
            f"16MP: {s17_mo:.0f}-{s17_mc:.0f} ms"
        ),
        "insns": live_17,
        "ms_cons": l17_mc,
        "ms_opt": l17_mo,
    })

    fx_w, fx_h = 64, 32
    fx_buf = bytes([(i * 29) & 0xFF for i in range(fx_w * fx_h * 2)])
    # Profile the real 720x480 live-view frame for the fixed-field halation path and the
    # YUYV glitch rack instead of extrapolating from a small tile.
    full_w, full_h = 720, 480
    full_buf = bytes([(i * 29) & 0xFF for i in range(full_w * full_h * 2)])
    FX_FULL_ADDR = 0x35000000
    prof.mu.mem_map(FX_FULL_ADDR, 0x100000)
    prof.mu.mem_write(FX_FULL_ADDR, full_buf)
    rc_hal, insns_hal, _ = prof.profile_call(prof.fn_apply_halation, FX_FULL_ADDR, full_w, full_h, 2, 0)
    assert rc_hal == 0
    ipp_hal = insns_hal / (full_w * full_h)
    lhal_mc, lhal_mo = estimate_ms(insns_hal, (GM1_OSD_PIXELS * 2) // 32)
    metrics.append({
        "name": "fx_halation_cine800t",
        "value": f"{ipp_hal:.1f} insns/px | 720x480: {lhal_mo:.1f}-{lhal_mc:.1f} ms",
        "insns": insns_hal,
        "ms_cons": lhal_mc,
        "ms_opt": lhal_mo,
    })

    prof.mu.mem_write(MOCK_YUYV_ADDR, fx_buf)
    rc_fx, insns_fx, _ = prof.profile_call(
        prof.fn_apply_light_leak, MOCK_YUYV_ADDR, fx_w, fx_h, 3, 42
    )
    assert rc_fx == 0
    ipp_fx = insns_fx / (fx_w * fx_h)
    live_fx = int(ipp_fx * GM1_OSD_PIXELS)
    lfx_mc, lfx_mo = estimate_ms(live_fx, (GM1_OSD_PIXELS * 2) // 32)
    metrics.append({
        "name": "fx_light_leak_dual",
        "value": f"{ipp_fx:.1f} insns/px | 720x480: {lfx_mo:.1f}-{lfx_mc:.1f} ms",
        "insns": live_fx,
        "ms_cons": lfx_mc,
        "ms_opt": lfx_mo,
    })

    prof.mu.mem_write(FX_FULL_ADDR, full_buf)
    rc_fx, insns_fx, _ = prof.profile_call(
        prof.fn_apply_glitch_rack,
        FX_FULL_ADDR,
        full_w,
        full_h,
        (1 << 5) | (1 << 8) | (1 << 2),
        0x1337,
    )
    assert rc_fx == 0
    ipp_fx = insns_fx / (full_w * full_h)
    gfx_mc, gfx_mo = estimate_ms(insns_fx, (GM1_OSD_PIXELS * 2) // 32)
    metrics.append({
        "name": "fx_glitch_bent_cmos",
        "value": f"{ipp_fx:.1f} insns/px | 720x480: {gfx_mo:.1f}-{gfx_mc:.1f} ms",
        "insns": insns_fx,
        "ms_cons": gfx_mc,
        "ms_opt": gfx_mo,
    })

    # Profile a warm, bounded frame. The fixed history pass makes linear
    # extrapolation to 16 MP misleading, so report only this measured workload.
    import zlib
    load, save = struct.unpack_from("<2I", prof.payload, 21*4)
    preview = struct.unpack_from("<I", prof.payload, 36*4)[0]
    desc, frame, sector = 0x34000000, 0x34001000, CALLER_BASE + 0x200
    prof.mu.mem_map(desc, 0x10000)
    assert prof.profile_call(save, sector, 512)[0] == 512
    cfg = bytearray(prof.mu.mem_read(sector, 512))
    cfg[5] = 0
    cfg[89] = 3  # VHS
    cfg[421] = 5  # fixed pattern
    cfg[425] = 0x80  # vignette
    cfg[429] = 0x81  # echo
    struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
    prof.mu.mem_write(sector, bytes(cfg))
    assert prof.profile_call(load, sector, 512)[0] == 0
    prof.mu.mem_write(desc, struct.pack("<5I4sI", frame, len(fx_buf), fx_w, fx_h, fx_w*2, b"YUYV", 1))
    for _ in range(2):
        prof.mu.mem_write(frame, fx_buf)
        rc, total, _ = prof.profile_call(preview, desc)
        assert rc < 0x80000000 and rc & 512
    slow, fast = estimate_ms(total)
    metrics.append(dict(name="lab_tape_sensor_echo_64x32", insns=total, ms_cons=slow, ms_opt=fast,
                        value=f"{total:,} insns for warm 64x32 preview"))
    metrics.extend(live_preview_benchmarks(payload_path))
    metrics.extend(stage6_ui_benchmarks(payload_path))
    return metrics


def stage6_ui_benchmarks(payload_path: Path) -> list[dict]:
    """Profile every Stage 6 interactive GM-STORM1 UI transition on real 722x480 32-bit
    VG_sRGBA_8888 OSD geometry (stride=2944, matching physical DMC-GM1 silicon).

    Target: every user-facing UI interaction strictly under 100 ms (conservative 150 MIPS + L1/L2)."""
    prof = ArmProfiler(payload_path, native_counter=native_counter())
    cold_start_fn = struct.unpack_from("<I", prof.payload, 30 * 4)[0]
    ipc_dispatch_fn = struct.unpack_from("<I", prof.payload, 44 * 4)[0]
    prof.mu.mem_map(0x34300000, 0x00200000)
    # Stub stock L1+UniPhier L2 inv (0x00030AC8) & clean-inv (0x00030AF2) with Thumb `bx lr`
    prof.mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
    prof.mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))

    flush_lines = 0

    def _on_flush(uc: Uc, _addr: int, _sz: int, _ud: object) -> None:
        nonlocal flush_lines
        nbytes = uc.reg_read(UC_ARM_REG_R1)
        flush_lines += (nbytes + 31) // 32

    prof.mu.hook_add(UC_HOOK_CODE, _on_flush, begin=0x00030AF2, end=0x00030AF2)
    prof.mu.ctl_remove_cache(0x00030AC0, 0x00030B00)

    assert prof.profile_call(cold_start_fn)[0] == prof.magic
    # Publish real physical GM1 32-bit OSD1 descriptor (722x480, stride=2944, Photo Style 1)
    osd1 = struct.pack("<10I", 0x4F534431, 0, 6, 0x14300000, 2944, 0, 0, 722, 480, 1)
    prof.mu.mem_write(0x331FEC40, osd1)

    seq = 0
    ring = [0] * 8
    results: list[dict] = []

    def push_key(key: int, shell_active: int = 1) -> None:
        nonlocal seq
        ring[seq & 7] = key
        seq += 1
        mbox = struct.pack("<3I8I", shell_active, key, seq, *ring)
        prof.mu.mem_write(0x331FECC0, mbox)

    def measure(name: str) -> dict:
        nonlocal flush_lines
        flush_lines = 0
        rc, insns, _ = prof.profile_call(ipc_dispatch_fn, 10, 0)
        mc, mo = estimate_ms(insns, flush_lines)
        entry = {
            "name": name,
            "insns": insns,
            "cleans": flush_lines,
            "ms_cons": mc,
            "ms_opt": mo,
            "value": f"{insns:,} insns ({flush_lines:,} L1/L2 lines) | est {mo:.2f}-{mc:.2f} ms",
            "rc": rc,
        }
        results.append(entry)
        return entry

    # 1. Open Quick Menu via Q.MENU (0x25)
    push_key(0x25)
    measure("ui_stage6_open_qmenu")

    # 2. Steady-state idle poll while shell open
    measure("ui_stage6_idle_poll")

    # 3. Scroll to cached recipe (ClassicChrome, index 1 — pre-cached at boot!)
    push_key(15)  # Rear Dial CW
    measure("ui_stage6_quick_scroll_cached")

    # 4. Scroll to uncached recipe (ClassicNeg, index 5 — triggers 150 ms debounced bake!)
    #    Step from index 1 -> 2 (Portra400, cached) -> 3 (Acros, cached) -> 4 (CineStill, cached) -> 5 (uncached)
    for _ in range(3):
        push_key(15)
        prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(15)
    measure("ui_stage6_quick_scroll_uncached")

    # 5. Deferred 15th idle tick that executes the background 9x9x9 ISP bake
    for _ in range(14):
        prof.profile_call(ipc_dispatch_fn, 10, 0)
    measure("ui_stage6_debounced_isp_bake")

    # 5b. Sliding-window scroll into indices 8..14 (past initial 8-row page)
    for _ in range(3):
        push_key(15)
        prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(15)
    measure("ui_stage6_quick_scroll_page_wrap")

    # 5c. Rapid 4-click rear-dial burst queued in MN103 ring buffer and drained in one ARM poll
    for _ in range(4):
        push_key(15)
    measure("ui_stage6_rapid_dial_burst_4x")

    # 6. Cycle custom slot via D-pad Right (4)
    push_key(4)
    measure("ui_stage6_slot_cycle_lr")

    # 7. Open full-screen LUT Editor via MENU/SET (7) (starts on GRADE_TAB[0] = BaseLut)
    push_key(7)
    measure("ui_stage6_open_lut_editor")

    # 7b. Edit BaseLut (idx 0) via Rear Dial CW (15), step down to Opacity (idx 1) & edit,
    #     step down to Contrast (idx 2) & edit
    push_key(15)
    measure("ui_stage6_edit_base_lut")
    push_key(6)  # Down -> Opacity (1)
    measure("ui_stage6_editor_row_nav")
    push_key(3)  # Left -> Opacity 95%
    measure("ui_stage6_edit_opacity")
    push_key(6)  # Down -> Contrast (2)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Right -> Contrast +1
    measure("ui_stage6_edit_contrast")

    # 8. Step down to SaveCustomSlot (idx 12) and hit MENU/SET (7) = Apply/Save Custom Slot
    for _ in range(10):  # 2 -> 12
        push_key(6)
        prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(7)
    measure("ui_stage6_apply_save_slot")

    # 8b. Cross Grade -> FX tab (12 -> 13 = GrainAlgo) and edit concrete FX fields:
    #     GrainAlgo (13), Halation (16), LightLeak (17), DateStamp (18), GlitchRack (19), UiPalette (25)
    push_key(6)  # 12 -> 13 (GrainAlgo, switches to FX tab!)
    measure("ui_stage6_tab_grade_to_fx")
    push_key(4)  # Right -> edit GrainAlgo
    measure("ui_stage6_edit_grain_algo")
    for _ in range(3):  # 13 -> 16 (Halation)
        push_key(6)
        prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Right -> edit Halation
    measure("ui_stage6_edit_halation")
    push_key(6)  # 16 -> 17 (LightLeak)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Right -> edit LightLeak
    measure("ui_stage6_edit_light_leak")
    push_key(6)  # 17 -> 18 (DateStamp)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Right -> edit DateStamp
    measure("ui_stage6_edit_date_stamp")

    # 8c. Step to GlitchRack (19), open GlitchRackScreen (MENU/SET), edit layer, return
    push_key(6)  # 18 -> 19 (GlitchRack)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(7)  # MENU/SET -> open GlitchRackScreen
    measure("ui_stage6_open_glitch_rack")
    push_key(4)  # Right -> adjust glitch layer
    measure("ui_stage6_edit_glitch_layer")
    push_key(0x25)  # Q.MENU -> back to Quick Menu
    measure("ui_stage6_glitch_back_to_quick")

    # 8d. Re-enter Editor -> step up (wrap 0 -> 25 = UiPalette) & edit palette live
    push_key(7)  # Open Editor
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(5)  # Up -> wrap to idx 25 (UiPalette)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Right -> cycle UiPalette
    measure("ui_stage6_edit_ui_palette")

    # 9. Return from LUT Editor to Quick Menu via Q.MENU (0x25)
    push_key(0x25)
    measure("ui_stage6_editor_back_to_quick")

    # 9b. Close shell cleanly via Q.MENU toggle on Quick Menu
    push_key(0x25)
    measure("ui_stage6_close_qmenu_toggle")

    # 9c. Reopen, tweak Contrast so a custom ISP bake is pending, then immediately DISP-close
    #     (measures worst-case synchronous Apply/ISP-commit + full OSD clear on exit!)
    push_key(0x25, shell_active=1)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(7)  # Open Editor
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(6)  # Opacity
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(4)  # Edit Opacity -> queues debounced ISP bake!
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(0x0A, shell_active=0)
    measure("ui_stage6_close_apply_pending")

    # 10. Clean close via DISP (0x0A) with no pending bake
    push_key(0x25, shell_active=1)
    prof.profile_call(ipc_dispatch_fn, 10, 0)
    push_key(0x0A, shell_active=0)
    measure("ui_stage6_close_disp")

    return results


def git_short_rev() -> str:
    try:
        return subprocess.check_output(
            ["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, text=True
        ).strip()
    except Exception:
        return "uncommitted"


def git_staged_summary(max_files: int = 4) -> str:
    try:
        out = subprocess.check_output(
            ["git", "diff", "--cached", "--name-only"], cwd=ROOT, text=True
        ).strip()
        files = [Path(p).name for p in out.splitlines() if p and p != "notes/PERF_LOG.md"]
        if not files:
            return ""
        shown = ", ".join(files[:max_files])
        if len(files) > max_files:
            shown += f", +{len(files) - max_files} more"
        return f"; staged: {shown}"
    except Exception:
        return ""


def annotate_perf_log(log_path: Path) -> int:
    """Annotate historical `(pre-commit)` headings in `notes/PERF_LOG.md` with the actual
    commit SHA + subject (since `pre-commit` records the parent commit SHA before commit creation).
    """
    import re

    out = subprocess.check_output(
        ["git", "log", "--format=%h\t%p\t%s"], cwd=ROOT, text=True
    )
    # Map parent_short -> (commit_short, subject)
    by_parent: dict[str, tuple[str, str]] = {}
    for line in out.splitlines():
        parts = line.split("\t", 2)
        if len(parts) != 3:
            continue
        sha, parents, subj = parts
        for p in parents.split():
            by_parent.setdefault(p[:7], (sha[:7], subj))

    pat = re.compile(r"^(## \d{4}-\d{2}-\d{2} \d{2}:\d{2}) — `([0-9a-f]{7,})` \(pre-commit(?:[^)]*)\)$")
    lines = log_path.read_text(encoding="utf-8").splitlines(keepends=True)
    updated = 0
    for idx, line in enumerate(lines):
        m = pat.match(line.rstrip("\r\n"))
        if not m:
            continue
        ts, parent_sha = m.group(1), m.group(2)[:7]
        if parent_sha in by_parent:
            commit_sha, subj = by_parent[parent_sha]
            lines[idx] = f"{ts} — `{commit_sha}` — {subj}\n"
            updated += 1
    log_path.write_text("".join(lines), encoding="utf-8")
    return updated


def append_perf_log(log_path: Path, metrics: list[dict], label: str) -> None:
    log_path.parent.mkdir(parents=True, exist_ok=True)
    if not log_path.exists():
        log_path.write_text(
            "# GM-STORM1 ARMv7-A Performance Log (Append-Only)\n\n"
            "Measured via Unicorn ARMv7-A instruction counts on compiled `gm1-payload.bin`.\n"
            "Latency band: optimistic `320 MIPS` (~400 MHz @ 0.8 IPC) to conservative `150 MIPS` (~250 MHz @ 0.6 IPC) + `40 ns/line` `DCCMVAC`.\n\n"
        )
    ts = datetime.now().strftime("%Y-%m-%d %H:%M")
    rev = git_short_rev()
    staged = git_staged_summary() if label == "pre-commit" else ""
    lines = [f"## {ts} — `{rev}` ({label}{staged})\n"]
    for m in metrics:
        lines.append(f"- `{m['name']}`: {m['value']}\n")
    lines.append("\n")
    with log_path.open("a", encoding="utf-8") as f:
        f.writelines(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run GM1 ARMv7-A Unicorn performance benchmarks")
    parser.add_argument("--payload", type=Path, default=PAYLOAD_BIN)
    parser.add_argument("--append-log", type=Path, default=None)
    parser.add_argument("--annotate-log", type=Path, default=None)
    parser.add_argument("--label", type=str, default="pre-commit")
    args = parser.parse_args()

    if args.annotate_log is not None:
        n = annotate_perf_log(args.annotate_log)
        print(f"[perf_bench] Annotated {n} commit headings in {args.annotate_log}")
        return 0

    metrics = run_all_benchmarks(args.payload)
    for m in metrics:
        print(f"  {m['name']:<38} {m['value']}")
    if args.append_log is not None:
        append_perf_log(args.append_log, metrics, args.label)
        print(f"[perf_bench] Appended section to {args.append_log}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
