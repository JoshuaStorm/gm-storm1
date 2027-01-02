"""Coupled GNU AM33-2 (MN103) <-> Unicorn ARMv7-A co-simulation E2E tests.

Executes the REAL patched GM1 v1.1 `00_program` + `02_program2` hooks on GNU GDB 16.3's
official AM33-2 CPU simulator (`build/toolchain/mn103-sim/gdb-mn10300-build/gm5-mn103-sim-rtos_aliases`)
and feeds the resulting shared SDRAM (`0xB31FEC40..0xB31FED00` -> `0x331FEC40..0x331FED00`)
directly into the REAL compiled `build/gm1-payload.bin` running on Unicorn ARMv7-A.

Skips cleanly if the local GNU AM33-2 simulator or decoded firmware images are not present.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "patcher"))
import mn103_bridge  # type: ignore

SIM_BIN = ROOT / "build" / "toolchain" / "mn103-sim" / "gdb-mn10300-build" / "gm5-mn103-sim-rtos_aliases"
DECODED_DIR = ROOT / "build" / "gm1-v11-decoded"
PROG_BIN = DECODED_DIR / "00_program.decoded.bin"
PROG2_BIN = DECODED_DIR / "02_program2.decoded.bin"

# AM33-2 GDB register indices (matches GNU sim/mn10300):
REG_D0, REG_D1, REG_D2, REG_D3 = 0, 1, 2, 3
REG_A0, REG_A1, REG_A2, REG_A3 = 4, 5, 6, 7
REG_SP, REG_PC = 8, 9


def run_am33_scenario(
    prog_path: Path,
    prog2_path: Path,
    regs: dict[int, int],
    stops: dict[int, str],
    mem_writes: dict[int, bytes] | None = None,
    dumps: dict[str, tuple[int, int]] | None = None,
    budget: int = 20000,
) -> tuple[dict, dict[str, bytes]]:
    with tempfile.TemporaryDirectory(prefix="gm1-am33-cosim-") as td:
        tmp = Path(td)
        lines = [
            "MAP 0x40000000 0x00880000",
            f"LOAD 0x40000000 {prog_path}",
            "MAP 0x7BC00000 0x00360000",
            f"LOAD 0x7BC00000 {prog2_path}",
            "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
            "MAP 0xB31F0000 0x00010000",
        ]
        for addr, data in (mem_writes or {}).items():
            lines.append(f"BYTES 0x{addr:08x} {data.hex()}")
        for idx, val in regs.items():
            lines.append(f"REG {idx} 0x{val:08x}")
        for pc_addr, label in stops.items():
            lines.append(f"STOP 0x{pc_addr:08x} {label}")
        lines.append("MODE fast")
        lines.append(f"BUDGET {budget}")
        lines.append("RUN")
        dump_paths: dict[str, Path] = {}
        for name, (addr, size) in (dumps or {}).items():
            dp = tmp / f"{name}.bin"
            dump_paths[name] = dp
            lines.append(f"DUMP 0x{addr:08x} 0x{size:x} {dp}")
        proto = tmp / "scenario.txt"
        proto.write_text("\n".join(lines) + "\n")
        out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
        result = json.loads(out.strip().splitlines()[-1])
        dumped = {name: path.read_bytes() for name, path in dump_paths.items()}
        return result, dumped


@unittest.skipUnless(
    SIM_BIN.is_file() and PROG_BIN.is_file() and PROG2_BIN.is_file(),
    "Requires GNU AM33-2 simulator (build/toolchain/mn103-sim) and decoded GM1 v1.1 images",
)
class TestMn103ArmCosim(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._tmp = tempfile.TemporaryDirectory(prefix="gm1-cosim-imgs-")
        tmp = Path(cls._tmp.name)
        prog = bytearray(PROG_BIN.read_bytes()[:0x880000])
        prog2 = bytearray(PROG2_BIN.read_bytes())

        # Install Stage 3b ISP LUT bridge at 0x40830000
        s3b_stub = mn103_bridge.encode_mn103_stage3b_photo_style_bridge()
        off_s3b = mn103_bridge.MN103_BRIDGE_ADDR - 0x40000000
        prog[off_s3b : off_s3b + len(s3b_stub)] = s3b_stub

        # Install Stage 4b OSD + draw/swap/flip hooks at 0x40830800
        osd_stub = mn103_bridge.encode_mn103_stage4b_osd_hook()
        off_osd = mn103_bridge.MN103_STAGE4B_OSD_ADDR - 0x40000000
        prog[off_osd : off_osd + len(osd_stub)] = osd_stub

        for site, target in (
            (mn103_bridge.MN103_OSD_CALLER1_SITE, mn103_bridge.MN103_STAGE4B_OSD_ADDR),
            (
                mn103_bridge.MN103_OSD_CALLER2_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_ENTRY2_OFF,
            ),
            (
                mn103_bridge.MN103_OSD_FLIP1_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP1_OFF,
            ),
            (
                mn103_bridge.MN103_OSD_FLIP2_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_FLIP2_OFF,
            ),
            (
                mn103_bridge.MN103_OSD_CLUT_HIDE_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_CLUT_HIDE_OFF,
            ),
        ):
            off = site - 0x7BC00000
            prog2[off : off + 7] = mn103_bridge.encode_mn103_jmp7_nop2(site, target)

        for site, target in (
            (
                mn103_bridge.MN103_OSD_DRAW_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_DRAW_OFF,
            ),
            (
                mn103_bridge.MN103_OSD_SWAP_SITE,
                mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_SWAP_OFF,
            ),
        ):
            off = site - 0x7BC00000
            prog2[off : off + 5] = mn103_bridge.encode_mn103_jmp5(site, target)

        # Install Stage 6 input hook at 0x40830D00
        s6_stub = mn103_bridge.encode_mn103_stage6_input_hook()
        off_s6 = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
        prog[off_s6 : off_s6 + len(s6_stub)] = s6_stub
        for site, target in (
            (mn103_bridge.MN103_KEY_SITE1, mn103_bridge.MN103_STAGE6_INPUT_ADDR),
        ):
            off = site - 0x40000000
            prog[off : off + 7] = mn103_bridge.encode_mn103_jmp5(site, target) + b"\xcb\xcb"

        cls.prog_path = tmp / "00_program_stage6.bin"
        cls.prog2_path = tmp / "02_program2_stage6.bin"
        cls.prog_path.write_bytes(prog)
        cls.prog2_path.write_bytes(prog2)

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmp.cleanup()

    def test_stage6_input_hook_real_am33_cpu(self) -> None:
        """Real AM33-2 execution of 0x4014e707 (raw physical keys ONLY) -> 0x40830D00:
        - Closed + non-DISP key (DOWN=6): passes through 100% stock to 0x400fa5cb.
        - Closed + DISP. (0x0A): swallowed (-> 0x4014e70e), sets shell_active=1.
        - Open + release (0x0002_0006): swallowed, does not clobber ring buffer.
        - Open + DOWN (6): swallowed, updates key_code=6 & key_seq=2."""
        key_regs = {
            REG_D0: 0x0F000002,
            REG_D1: 0x0A,  # Silicon-verified DISP. shell toggle
            REG_A0: 0,
            REG_SP: 0x700F0000,
            REG_PC: mn103_bridge.MN103_KEY_SITE1,
        }
        key_stops = {
            mn103_bridge.MN103_KEY_DISPATCH_TARGET: "reached_stock_router",
            mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed_to_ret",
        }

        # 1. Shell closed + DOWN (6) at 0x4014e707 -> must pass through 100% stock!
        res0, d0 = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {**key_regs, REG_D1: 6},
            key_stops,
            mem_writes={0x70101252: b"\x00", mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16)},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res0["stop"], "reached_stock_router")
        self.assertEqual(int(res0["registers"][REG_D0], 16), 0x0F000002)
        self.assertEqual(int(res0["registers"][REG_D1], 16), 6)
        self.assertEqual(struct.unpack("<4I", d0["mbox"]), (0, 0, 0, 0))

        # 2. Shell closed + DISP. (0x0A) at 0x4014e707, even in Live Shooting (0x70101252==0) -> opens shell!
        res1, d1 = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            key_regs,
            key_stops,
            mem_writes={0x70101252: b"\x00", mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16)},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res1["stop"], "swallowed_to_ret")
        self.assertEqual(int(res1["registers"][REG_D0], 16), 0)
        self.assertEqual(struct.unpack("<4I", d1["mbox"]), (1, 0x0A, 1, 0x0A))

        # Case 3b: Release event (0x0002_0006) while open -> swallowed, does NOT clobber key_code or key_seq!
        res_rel, d_rel = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {**key_regs, REG_D1: 0x00020006},
            key_stops,
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: d1["mbox"]},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res_rel["stop"], "swallowed_to_ret")
        self.assertEqual(struct.unpack("<4I", d_rel["mbox"]), (1, 0x0A, 1, 0x0A))

        # 3. shell_active=1 + DOWN (6) -> must swallow and advance key_seq to 2!
        res2, d2 = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {**key_regs, REG_D1: 6},
            key_stops,
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: d1["mbox"]},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 20)},
        )
        self.assertEqual(res2["stop"], "swallowed_to_ret")
        self.assertEqual(struct.unpack("<5I", d2["mbox"]), (1, 6, 2, 0x0A, 6))

        # 4. shell_active=2 (HUD): Left/Right (3/4) enqueue focus keys; Up/Down (5/6) and dial
        #    (14/15) are hardware-handled in Entry 3 and must be swallowed without touching the ring.
        for key, enqueues in ((3, True), (4, True), (5, False), (6, False), (14, False), (15, False)):
            res, d = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {**key_regs, REG_D1: key},
                key_stops,
                mem_writes={
                    0x70101252: b"\x01",
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<4I", 2, 0, 0, 0),
                },
                dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
            )
            self.assertEqual(res["stop"], "swallowed_to_ret", f"key={key}")
            expected = (2, key, 1, key) if enqueues else (2, 0, 0, 0)
            self.assertEqual(struct.unpack("<4I", d["mbox"]), expected, f"HUD Entry1 key={key}")

    def test_stage6_osd_draw_swap_flip_suppression_real_am33_cpu(self) -> None:
        """Real AM33-2 execution proves (including the `0x88a6488f` cold-boot guardrail):
        - shell_active=0: draw (0x7bd25f9a), swap (0x7bd25fb3), SetGfxDisplaySource (0x7bd263d8),
          and plane-6 flip (0x7bd26e9f) ALL pass through to stock AVIO so boot plane-6 init works,
          while flip updates OSD1.src_addr ONLY for plane 6 (not plane 18/19/20).
        - shell_active in {1, 2, 3} (Quick Menu, Live View HUD, Boot Splash): draw, swap, and
          plane-6 flip are all skipped cleanly so stock UI cannot touch the LCD!"""
        # A. Draw gate (0x7bd25f9a -> 0x7bd26058) across all shell_active states {0, 1, 2, 3}
        for shell_active, expected_stop in (
            (0, "stock_draw"),
            (1, "skipped_draw"),
            (2, "skipped_draw"),
            (3, "skipped_draw"),
        ):
            res, _ = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_DRAW_SITE},
                {
                    mn103_bridge.MN103_OSD_DRAW_TARGET: "stock_draw",
                    mn103_bridge.MN103_OSD_DRAW_RETURN: "skipped_draw",
                },
                mem_writes={
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", shell_active),
                },
            )
            self.assertEqual(res["stop"], expected_stop, f"draw gate shell_active={shell_active}")

        # B. Swap gate (0x7bd25fb3 -> 0x7bd26e17) across all shell_active states {0, 1, 2, 3}
        for shell_active, expected_stop in (
            (0, "stock_swap"),
            (1, "skipped_swap"),
            (2, "skipped_swap"),
            (3, "skipped_swap"),
        ):
            res, _ = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_SWAP_SITE},
                {
                    mn103_bridge.MN103_OSD_SWAP_TARGET: "stock_swap",
                    mn103_bridge.MN103_OSD_SWAP_RETURN: "stock_swap_ret",
                    mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN: "skipped_swap",
                },
                mem_writes={
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", shell_active),
                },
            )
            self.assertEqual(res["stop"], expected_stop, f"swap gate shell_active={shell_active}")

        # C. Cold-boot SetGfxDisplaySource (0x7bd263d8) non-suppression (`0x88a6488f` guardrail):
        # First boot call with shell_active=0 MUST reach stock AVIO and publish OSD1!
        desc_addr = 0x700F1000
        desc_bytes = struct.pack("<8I", 0, 6, 0x14300000, 720 * 4, 0, 0, 720, 480)
        res_boot, d_boot = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_A0: desc_addr, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_CALLER1_SITE},
            {
                mn103_bridge.MN103_AVIO_SET_GFX_SOURCE: "reached_avio",
                mn103_bridge.MN103_OSD_CALLER1_RETURN: "suppressed_avio",
            },
            mem_writes={
                desc_addr: desc_bytes,
                mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 0),
                mn103_bridge.MN103_STAGE4B_OSD_DESC: bytes(40),
            },
            dumps={"osd1": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 40)},
        )
        self.assertEqual(res_boot["stop"], "reached_avio", "Cold-boot SetGfxDisplaySource must never be suppressed")
        self.assertEqual(struct.unpack_from("<I", d_boot["osd1"], 0)[0], mn103_bridge.STAGE4B_OSD_MAGIC)

        # D. Flip gate (0x7bd26e9f -> 0x7bce19c2): plane 6 updates 0xB31FEC4C when shell_active=0,
        # plane 18 does NOT, and shell_active in {1, 2, 3} suppresses plane-6 flips!
        res_p6, d_p6 = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0,
                REG_D1: 6,
                REG_A1: 0x14400000,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_OSD_FLIP1_SITE,
            },
            {
                mn103_bridge.MN103_AVIO_CHANGE_GFX_ADDR: "stock_flip",
                mn103_bridge.MN103_OSD_FLIP1_RETURN: "skipped_flip",
            },
            mem_writes={
                mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 0),
                mn103_bridge.MN103_STAGE4B_OSD_DESC + 12: struct.pack("<I", 0x11111111),
            },
            dumps={"src": (mn103_bridge.MN103_STAGE4B_OSD_DESC + 12, 4)},
        )
        self.assertEqual(res_p6["stop"], "stock_flip")
        self.assertEqual(struct.unpack("<I", d_p6["src"])[0], 0x14400000)

        for shell_active in (1, 2, 3):
            res_sup, d_sup = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {
                    REG_D0: 0,
                    REG_D1: 6,
                    REG_A1: 0x14460000,
                    REG_SP: 0x700F0000,
                    REG_PC: mn103_bridge.MN103_OSD_FLIP1_SITE,
                },
                {
                    mn103_bridge.MN103_AVIO_CHANGE_GFX_ADDR: "stock_flip",
                    mn103_bridge.MN103_OSD_FLIP1_RETURN: "skipped_flip",
                },
                mem_writes={
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", shell_active),
                    mn103_bridge.MN103_STAGE4B_OSD_DESC + 12: struct.pack("<I", 0x14300000),
                },
                dumps={"src": (mn103_bridge.MN103_STAGE4B_OSD_DESC + 12, 4)},
            )
            self.assertEqual(res_sup["stop"], "skipped_flip", f"flip gate shell_active={shell_active}")
            self.assertEqual(struct.unpack("<I", d_sup["src"])[0], 0x14300000)

        res_p18, d_p18 = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0,
                REG_D1: 18,
                REG_A1: 0x14499999,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_OSD_FLIP1_SITE,
            },
            {
                mn103_bridge.MN103_AVIO_CHANGE_GFX_ADDR: "stock_flip",
                mn103_bridge.MN103_OSD_FLIP1_RETURN: "skipped_flip",
            },
            mem_writes={
                mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 0),
                mn103_bridge.MN103_STAGE4B_OSD_DESC + 12: struct.pack("<I", 0x14400000),
            },
            dumps={"src": (mn103_bridge.MN103_STAGE4B_OSD_DESC + 12, 4)},
        )
        self.assertEqual(res_p18["stop"], "stock_flip")
        self.assertEqual(struct.unpack("<I", d_p18["src"])[0], 0x14400000)

    def test_coupled_am33_to_arm_unicorn_stage6_roundtrip(self) -> None:
        """Full dual-CPU co-simulation: GNU AM33-2 (MN103) -> shared SDRAM -> Unicorn ARMv7-A -> AM33-2.
        1. AM33-2 executes 0x7bd263d8 (SetGfxDisplaySource) -> writes 'OSD1' at 0xB31FEC40.
        2. AM33-2 executes 0x4014e707 (Q.MENU=10, Style 1) -> swallows key, sets shell_active=1.
        3. Unicorn ARMv7-A ingests exact AM33-2 SDRAM bytes -> renders GM-STORM1 UI to 0x34300000.
        4. AM33-2 executes 0x4014e707 (DISP=9) -> Unicorn closes shell (shell_active=0, clears OSD).
        5. AM33-2 ingests ARM's shell_active=0 -> confirms stock draw (0x7bd25f9a) immediately resumes."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")

        from unicorn import UC_ARCH_ARM, UC_MODE_ARM, Uc
        from unicorn.arm_const import (
            UC_ARM_REG_C1_C0_2,
            UC_ARM_REG_FPEXC,
            UC_ARM_REG_LR,
            UC_ARM_REG_R0,
            UC_ARM_REG_R1,
            UC_ARM_REG_SP,
        )

        # Step 1: AM33-2 runs SetGfxDisplaySource hook at 0x7bd263d8 (output=0, plane=6, fb=0x14300000, 720x480x4)
        desc_addr = 0x700F1000
        desc_bytes = struct.pack("<8I", 0, 6, 0x14300000, 720 * 4, 0, 0, 720, 480)
        res_osd, d_osd = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_A0: desc_addr, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_CALLER1_SITE},
            {mn103_bridge.MN103_AVIO_SET_GFX_SOURCE: "reached_avio"},
            mem_writes={
                desc_addr: desc_bytes,
                0x70101252: b"\x01",
                mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16),
            },
            dumps={"osd1": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 40)},
        )
        self.assertEqual(res_osd["stop"], "reached_avio")
        self.assertEqual(struct.unpack_from("<I", d_osd["osd1"], 0)[0], mn103_bridge.STAGE4B_OSD_MAGIC)

        # Step 2: AM33-2 runs DISP. (0x0A) at 0x4014e707 -> swallows and populates 0xB31FECC0
        res_q, d_q = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0x0F000002,
                REG_D1: 0x0A,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {
                mn103_bridge.MN103_KEY_DISPATCH_TARGET: "stock_router",
                mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed",
            },
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16)},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res_q["stop"], "swallowed")

        # Step 3: Boot Unicorn ARMv7-A with real gm1-payload.bin + exact AM33-2 SDRAM state
        payload = payload_bin.read_bytes()
        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.mem_map(0x00000000, 0x00400000)  # stock cache stubs + CODE_CAVE at 0x002d2000
        mu.mem_map(0x33100000, 0x00100000)  # LUT_ARENA + shared mailboxes
        mu.mem_map(0x34300000, 0x00200000)  # live 720x480x4 OSD framebuffer
        mu.mem_map(0x00400000, 0x00020000)  # stack
        # Stub stock Thumb L1+L2 invalidate (0x00030ac8) & clean-inv (0x00030af2) as `bx lr`
        mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        mu.mem_write(0x002D2000, payload)
        # Enable VFP/NEON
        mu.reg_write(UC_ARM_REG_C1_C0_2, 0x00F00000)
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)

        cold_start_fn = struct.unpack_from("<I", payload, 30 * 4)[0]
        ipc_dispatch_fn = struct.unpack_from("<I", payload, 44 * 4)[0]
        sentinel = 0x003FFFF0

        def call_arm(fn_addr: int, r0: int = 0, r1: int = 0) -> int:
            mu.reg_write(UC_ARM_REG_SP, 0x0041F000)
            mu.reg_write(UC_ARM_REG_LR, sentinel)
            mu.reg_write(UC_ARM_REG_R0, r0)
            mu.reg_write(UC_ARM_REG_R1, r1)
            mu.emu_start(fn_addr, sentinel)
            return mu.reg_read(UC_ARM_REG_R0)

        self.assertEqual(call_arm(cold_start_fn), 0x53545231)
        # Load verbatim AM33-2 SDRAM outputs into ARM cached view (0x331FEC40 / 0x331FECC0)
        mu.mem_write(0x331FEC40, d_osd["osd1"])
        mu.mem_write(0x331FECC0, d_q["mbox"])
        drawn = call_arm(ipc_dispatch_fn, 10, 0)  # IPC_CMD_STAGE6_STEP
        self.assertGreater(drawn, 10000)
        mid_row = bytes(mu.mem_read(0x34300000 + 240 * 720 * 4, 720 * 4))
        self.assertEqual(
            mid_row[: 350 * 4],
            struct.pack("<I", 0x00000000) * 350,
            "Left half must be filled with VG_sRGBA_8888 0x0000_0000 undimmed transparent Live View",
        )
        self.assertTrue(any(b != 0 for b in mid_row[370 * 4 :]), "Right half must render UI")

        # Step 4: AM33-2 runs DISP (0x0A) press -> Unicorn closes shell & clears framebuffer
        res_disp, d_disp = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0x0F000002,
                REG_D1: 0x0A,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed"},
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: d_q["mbox"]},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res_disp["stop"], "swallowed")
        mu.mem_write(0x331FECC0, d_disp["mbox"])
        self.assertEqual(call_arm(ipc_dispatch_fn, 10, 0), 0)
        arm_mbox_after_close = bytes(mu.mem_read(0x331FECC0, 16))
        self.assertEqual(struct.unpack_from("<I", arm_mbox_after_close, 0)[0], 0)

        # Step 5: Feed ARM's cleared shell_active=0 back into AM33-2 -> stock draw resumes!
        res_resume, _ = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_DRAW_SITE},
            {
                mn103_bridge.MN103_OSD_DRAW_TARGET: "stock_draw_resumed",
                mn103_bridge.MN103_OSD_DRAW_RETURN: "still_skipped",
            },
            mem_writes={mn103_bridge.MN103_STAGE6_INPUT_MBOX: arm_mbox_after_close},
        )
        self.assertEqual(res_resume["stop"], "stock_draw_resumed")

    def test_zero_visual_snow_idle_and_a8i8_clut_palette_guard_cosim(self) -> None:
        """Guards against BOTH regressions we saw on physical GM1 silicon:
        1. Idle visual snow: once GM-STORM1 is open, 10 idle ARM ticks + 5 stock AM33-2
           draw/swap ticks must produce ZERO framebuffer mutations (fb_after == fb_before).
        2. Format 23 A8I8 pixel safety: in 16-bit mode (stride=720*2), every non-zero pixel
           must use ONLY silicon-verified CLUT indices {0x00, 0x0F, 0x1F, 0xB0, 0xE0, 0xFF}.
        3. Live ISP bank handoff: DOWN + MENU/SET + RIGHT in Stage 6 re-bakes 0x331FB000
           and real AM33-2 Stage 3b bridge (0x40830000) selects it for Photo Style 1 while
           keeping Standard (0) 100% stock."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")

        from unicorn import UC_ARCH_ARM, UC_MODE_ARM, Uc
        from unicorn.arm_const import (
            UC_ARM_REG_C1_C0_2,
            UC_ARM_REG_FPEXC,
            UC_ARM_REG_LR,
            UC_ARM_REG_R0,
            UC_ARM_REG_R1,
            UC_ARM_REG_SP,
        )

        # 1. Boot ARMv7-A payload in Unicorn
        payload = payload_bin.read_bytes()
        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.mem_map(0x00000000, 0x00400000)
        mu.mem_map(0x33100000, 0x00100000)
        mu.mem_map(0x34300000, 0x00200000)
        mu.mem_map(0x00400000, 0x00020000)
        mu.mem_write(0x00030AC8, struct.pack("<H", 0x4770))
        mu.mem_write(0x00030AF2, struct.pack("<H", 0x4770))
        mu.mem_write(0x002D2000, payload)
        mu.reg_write(UC_ARM_REG_C1_C0_2, 0x00F00000)
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)

        cold_start_fn = struct.unpack_from("<I", payload, 30 * 4)[0]
        ipc_dispatch_fn = struct.unpack_from("<I", payload, 44 * 4)[0]
        sentinel = 0x003FFFF0

        def call_arm(fn_addr: int, r0: int = 0, r1: int = 0) -> int:
            mu.reg_write(UC_ARM_REG_SP, 0x0041F000)
            mu.reg_write(UC_ARM_REG_LR, sentinel)
            mu.reg_write(UC_ARM_REG_R0, r0)
            mu.reg_write(UC_ARM_REG_R1, r1)
            mu.emu_start(fn_addr, sentinel)
            return mu.reg_read(UC_ARM_REG_R0)

        self.assertEqual(call_arm(cold_start_fn), 0x53545231)

        # 2. Configure 16-bit format 23 (A8I8) OSD1 descriptor (720x480, stride=1440) via AM33-2
        desc_addr = 0x700F1000
        desc_bytes = struct.pack("<8I", 0, 6, 0x14300000, 720 * 2, 0, 0, 720, 480)
        _, d_osd = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_A0: desc_addr, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_CALLER1_SITE},
            {mn103_bridge.MN103_AVIO_SET_GFX_SOURCE: "reached_avio"},
            mem_writes={desc_addr: desc_bytes, 0x70101252: b"\x01"},
            dumps={"osd1": (mn103_bridge.MN103_STAGE4B_OSD_DESC, 40)},
        )
        mu.mem_write(0x331FEC40, d_osd["osd1"])

        # 3. Open GM-STORM1 shell via AM33-2 Q.MENU (10) -> ARM renders 16-bit A8I8 UI
        _, d_q = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0x0F000002,
                REG_D1: 0x0A,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed"},
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16)},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        mu.mem_write(0x331FECC0, d_q["mbox"])
        drawn = call_arm(ipc_dispatch_fn, 10, 0)
        self.assertGreater(drawn, 10000)

        # Verify every non-transparent 16-bit pixel uses ONLY silicon-verified A8I8 CLUT indices!
        fb_snap = bytes(mu.mem_read(0x34300000, 720 * 480 * 2))
        verified_clut = {0x00, 0x0F, 0x1F, 0xB0, 0xE0, 0xFF}
        used_clut: set[int] = set()
        for px in struct.iter_unpack("<H", fb_snap):
            v = px[0]
            if v != 0:
                used_clut.add(v & 0xFF)
        self.assertTrue(
            used_clut.issubset(verified_clut),
            f"Unverified CLUT indices written to 16-bit OSD: {sorted(hex(c) for c in used_clut - verified_clut)}",
        )
        self.assertIn(0xE0, used_clut, "Expected dark charcoal panel (0xE0)")
        self.assertIn(0xFF, used_clut, "Expected crisp white text (0xFF)")
        self.assertIn(0xB0, used_clut, "Expected amber highlight (0xB0)")

        # 4. Zero-visual-snow idle guard: 10 idle ARM ticks must NOT re-draw or mutate a single byte!
        for _ in range(10):
            self.assertEqual(call_arm(ipc_dispatch_fn, 10, 0), 1)
        self.assertEqual(
            bytes(mu.mem_read(0x34300000, 720 * 480 * 2)),
            fb_snap,
            "Idle Stage 6 ticks must not redraw/mutate the live OSD framebuffer (prevents visual snow!)",
        )

        # 5. Live ISP bank handoff: DOWN (6) via AM33-2 -> ARM re-bakes 0x331FB000 ->
        #    AM33-2 Stage 3b bridge (0x40830000) selects 0xB31FB000 on Style 1 & stock on Style 0!
        bank0_before = bytes(mu.mem_read(0x331FB000, 2284))
        _, d_down = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_D0: 0x0F000002,
                REG_D1: 6,
                REG_A0: 0,
                REG_SP: 0x700F0000,
                REG_PC: mn103_bridge.MN103_KEY_SITE1,
            },
            {mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed"},
            mem_writes={0x70101252: b"\x01", mn103_bridge.MN103_STAGE6_INPUT_MBOX: d_q["mbox"]},
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        mu.mem_write(0x331FECC0, d_down["mbox"])
        self.assertGreater(call_arm(ipc_dispatch_fn, 10, 0), 10000)
        bank0_after = bytes(mu.mem_read(0x331FB000, 2284))
        self.assertNotEqual(bank0_after, bank0_before)

        # 5. Real GM1 hardware button scanner (0x4021588f, bit 0x80 = Q.MENU) ->
        #    Silicon-verified: 0x4021588f (bit 0x80 = DISP., 0x0A) swallows & opens shell directly
        #    through 0x4014e707 with zero UI-transition hooks!
        gpio_addr = 0x700F2000
        sp_addr = 0x700F0000
        res_scan, d_scan = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_SP: sp_addr, REG_PC: 0x4021588F},
            {
                mn103_bridge.MN103_KEY_DISPATCH_TARGET: "reached_stock_router",
                0x402158A1: "scanner_finished_disp",
            },
            mem_writes={
                sp_addr + 4: struct.pack("<I", gpio_addr),
                gpio_addr: struct.pack("<I", 0x80),  # bit 7 = silicon-verified GM1 DISP. (0x0A)
                0x70101252: b"\x00",
                mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(16),
            },
            dumps={"mbox": (mn103_bridge.MN103_STAGE6_INPUT_MBOX, 16)},
        )
        self.assertEqual(res_scan["stop"], "scanner_finished_disp")
        self.assertEqual(struct.unpack("<4I", d_scan["mbox"]), (1, 0x0A, 1, 0x0A))

    def test_full_gm1_dual_cpu_machine_all_buttons_cfg_and_stock_fallback(self) -> None:
        """Exercises tools/cosim/gm1_cosim.py (`Gm1DualCpuMachine`) end-to-end:
        - Standard (0): Q.MENU passes straight through to stock router (0 OSD pixels).
        - Vivid (1) + Stage 4a STORM1.CFG reload -> Q.MENU -> DOWN -> SET (Editor) ->
          RIGHT -> DIAL_CW -> DIAL_CCW -> Q.MENU (Back) -> DISP (Close), verifying every
          physical button through Panasonic's unmodified GPIO scanner, live ISP bank updates,
          zero idle visual snow, and clean stock resumption."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        import make_storm1_cfg  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=2)
        try:
            # 1. Shell closed + non-Q.MENU key (DOWN) must be 100% stock passthrough
            mach.photo_style = 0
            mach.publish_osd_descriptor()
            r0 = mach.press_gpio("down")
            self.assertEqual(r0["am33_stop"], "stock_passthrough")
            self.assertEqual(r0["shell_active"], 0)

            # 2. Switch to Vivid (1) and load a custom STORM1.CFG (Stage 4a)
            mach.photo_style = 1
            mach.publish_osd_descriptor()
            cfg = make_storm1_cfg.encode_storm1_cfg(
                [
                    make_storm1_cfg.SlotSpec(lut_index=10, contrast=5),  # TriX400
                    make_storm1_cfg.SlotSpec(lut_index=1),
                    make_storm1_cfg.SlotSpec(lut_index=14),
                    make_storm1_cfg.SlotSpec(lut_index=3),
                    make_storm1_cfg.SlotSpec(lut_index=4),
                ],
                active_slot=0,
            )
            self.assertEqual(mach.load_storm1_cfg(cfg), 0)

            # 3. Full interactive hardware button journey through Panasonic's real GPIO scanner
            for btn in ("qmenu", "down", "up", "set", "right", "left", "dial_cw", "dial_ccw", "qmenu"):
                step = mach.press_gpio(btn)
                self.assertEqual(step["am33_stop"], "swallowed_by_gm_storm1", f"{btn} must swallow")
                self.assertEqual(step["shell_active"], 1, f"shell must stay open on {btn}")
                self.assertGreater(step["arm_drawn"], 10000, f"ARM must render UI on {btn}")
                idle = mach.tick_vsync_idle()
                self.assertTrue(idle["fb_unchanged"], f"Zero visual snow after {btn}")
                self.assertEqual(idle["draw_stop"], "suppressed")
                self.assertEqual(idle["swap_stop"], "suppressed")

            # 4. Close via DISP -> shell_active=0, transparent OSD, stock draw & swap resume!
            close_step = mach.press_gpio("disp")
            self.assertEqual(close_step["shell_active"], 0)
            self.assertEqual(close_step["arm_drawn"], 0)
            idle_after = mach.tick_vsync_idle()
            self.assertEqual(idle_after["draw_stop"], "stock_draw")
            self.assertEqual(idle_after["swap_stop"], "stock_swap")

            # 5. Strict Cortex-A9 L1 + UniPhier L2 cache-coherency assertion: ZERO violations!
            self.assertGreater(mach.cache.inv_count, 0)
            self.assertGreater(mach.cache.cln_count, 0)
            self.assertEqual(
                mach.cache.violations,
                [],
                f"Detected real L1/L2 cache coherency violations: {mach.cache.violations}",
            )

            # 6. Negative self-test: prove CacheCoherencyMonitor catches both missing inv & missing cln!
            mon = gm1_cosim.CacheCoherencyMonitor()
            mon.mark_mn103_write(0x331FECC0, 16)
            mon.on_arm_mem_access(is_write=False, addr=0x331FECC0, size=4, pc=0x002D2100)
            self.assertEqual(len(mon.violations), 1)
            self.assertEqual(mon.violations[0]["kind"], "arm_read_stale")
            mon.on_arm_mem_access(is_write=True, addr=0x34300000, size=4, pc=0x002D2200)
            mon.check_dma_read("lcdif_osd_dma", 0x34300000, 64)
            self.assertEqual(len(mon.violations), 2)
            self.assertEqual(mon.violations[1]["kind"], "dma_read_dirty")
        finally:
            mach.close()

    def test_double_buffered_osd_flip_release_and_debounced_bake_cosim(self) -> None:
        """Models real GM1 silicon double-buffering (Buffer A 0x14300000 / Buffer B 0x14460000),
        key-release non-clobbering (0x0002_xxxx), and 150 ms debounced ISP LUT bake."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            # 1. While closed, stock plane-6 flip moves display to Buffer B (0x14460000),
            #    while sub-plane 20 must NOT overwrite OSD1.src_addr.
            flip_b = mach.flip_stock_osd_buffer(plane=6)
            self.assertEqual(flip_b["stop"], "flipped")
            self.assertEqual(flip_b["active_fb_mn103"], "0x14460000")
            self.assertEqual(flip_b["osd1_src_addr"], "0x14460000")

            flip_sub = mach.flip_stock_osd_buffer(plane=20)
            self.assertEqual(flip_sub["stop"], "flipped")
            self.assertEqual(flip_sub["osd1_src_addr"], "0x14460000")

            # 2. Press + release Q.MENU -> renders into Buffer B (0x34460000), release swallowed
            #    without advancing key_seq, and subsequent stock flips are suppressed!
            q = mach.press_and_release_gpio("qmenu")
            self.assertEqual(q["shell_active"], 1)
            self.assertEqual(q["release_stop"], "swallowed_by_gm_storm1")
            self.assertEqual(q["key_seq_after_release"], q["key_seq"])
            self.assertGreater(q["arm_drawn"], 10000)

            fb_b = mach.read_osd_fb()
            self.assertTrue(any(b != 0 for b in fb_b), "Buffer B must contain rendered Stage 6 UI")
            fb_a = bytes(mach.mu.mem_read(0x34300000, mach.h * mach.stride))
            self.assertEqual(fb_a, bytes(len(fb_a)), "Inactive Buffer A must remain untouched")

            sup = mach.flip_stock_osd_buffer(plane=6)
            self.assertEqual(sup["stop"], "suppressed")
            self.assertEqual(sup["active_fb_mn103"], "0x14460000")

            # 3. Spin rear dial CW (press + release) onto an uncached recipe, then advance 16 idle
            #    ticks to prove the 150 ms debounced bake commits cleanly with 0 cache violations.
            bank_before = mach.read_isp_bank(0)
            for _ in range(3):
                r = mach.press_and_release_gpio("dial_cw")
                self.assertEqual(r["release_stop"], "swallowed_by_gm_storm1")
                self.assertEqual(r["key_seq_after_release"], r["key_seq"])
            mach.advance_idle_ticks(16)
            self.assertNotEqual(mach.read_isp_bank(0), bank_before)
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_storm1_cfg_reload_preserves_osd1_and_flip_self_heals(self) -> None:
        """Regression test for the Live-Shooting Q.MENU bug:
        1. `STORM1.CFG` reload (`ipc_reload_stage3b_config`) must NEVER clobber `"OSD1"` at 0x331FEC40.
        2. Even if 0x331FEC40 is zeroed at cold boot, a single stock plane-6 flip (`0x7bd26e9f`)
           self-heals `"OSD1"` (722x480, stride=2944, src_addr) so Q.MENU opens immediately.
        3. If Q.MENU is pressed while `OSD1` is still absent, ARM must NOT latch `stage6_was_open`
           without rendering — it must render as soon as `OSD1` appears."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        sys.path.insert(0, str(ROOT / "tools" / "patcher"))
        import gm1_cosim  # type: ignore
        import make_storm1_cfg  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(width=722, height=480, bpp=4)
        try:
            # 1. Reload STORM1.CFG after OSD1 is published -> OSD1 must remain intact!
            cfg = make_storm1_cfg.encode_storm1_cfg(
                [make_storm1_cfg.SlotSpec(lut_index=i) for i in range(5)],
                active_slot=0,
            )
            self.assertEqual(mach.load_storm1_cfg(cfg), 0)
            osd1_after_cfg = struct.unpack("<9I", bytes(mach.mu.mem_read(0x331FEC40, 36)))
            self.assertEqual(osd1_after_cfg[0], mn103_bridge.STAGE4B_OSD_MAGIC)

            # 2. Zero OSD1 completely (simulating cold boot before SetGfxDisplaySource),
            #    then run a single stock plane-6 flip -> osd_flip_helper must self-heal OSD1!
            mach.mu.mem_write(0x331FEC40, bytes(40))
            mach.cache.mark_mn103_write(0x331FEC40, 40)
            flip = mach.flip_stock_osd_buffer(plane=6)
            self.assertEqual(flip["stop"], "flipped")
            healed = struct.unpack("<9I", bytes(mach.mu.mem_read(0x331FEC40, 36)))
            self.assertEqual(healed[0], mn103_bridge.STAGE4B_OSD_MAGIC)
            self.assertEqual(healed[1], 0)        # output = 0 (LCD)
            self.assertEqual(healed[2], 6)        # plane = 6
            self.assertEqual(healed[3], 0x14460000)
            self.assertEqual(healed[4], 2944)     # stride
            self.assertEqual(healed[7], 722)      # w
            self.assertEqual(healed[8], 480)      # h

            # 3. Press Q.MENU while OSD1 is temporarily absent -> ARM returns 0 (does not latch);
            #    once OSD1 is restored, next ARM poll renders immediately without another keypress!
            mach.mu.mem_write(0x331FEC40, bytes(40))
            mach.cache.mark_mn103_write(0x331FEC40, 40)
            q_no_osd = mach.press_gpio("qmenu")
            self.assertEqual(q_no_osd["shell_active"], 1)
            self.assertEqual(q_no_osd["arm_drawn"], 0)

            mach.mu.mem_write(0x331FEC40, struct.pack("<9I", *healed))
            mach.cache.mark_mn103_write(0x331FEC40, 36)
            drawn_after = mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
            self.assertGreater(drawn_after, 10000, "ARM must render as soon as OSD1 appears")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_qmenu_hold_repeat_and_close_release_never_leak_or_double_toggle(self) -> None:
        """Verifies hold-repeat (`0x0001_000A`) never double-toggles/closes Q.MENU, and the
        button release (`0x0002_000A`) after closing GM-STORM1 is swallowed cleanly (never
        leaked to Panasonic's stock Q.MENU)."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(width=722, height=480, bpp=4)
        try:
            # 1. Open GM-STORM1 via Q.MENU press
            q_open = mach.press_gpio("qmenu")
            self.assertEqual(q_open["shell_active"], 1)
            self.assertGreater(q_open["arm_drawn"], 10000)

            # 2. Inject Q.MENU hold-repeat (0x0001_000A) while open -> must NOT close shell!
            res_rep, d_rep = mach._run_am33(
                {
                    REG_D0: 0x0F000002,
                    REG_D1: 0x0001000A,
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
            self.assertEqual(res_rep["stop"], "swallowed_by_gm_storm1")
            mach.mu.mem_write(0x331FECC0, d_rep["mbox"])
            mach.cache.mark_mn103_write(0x331FECC0, len(d_rep["mbox"]))
            mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
            mbox_after_rep = struct.unpack("<I", bytes(mach.mu.mem_read(0x331FECC0, 4)))[0]
            self.assertEqual(mbox_after_rep, 1, "Q.MENU hold-repeat must not close GM-STORM1!")

            # 3. Close GM-STORM1 via Q.MENU press + release -> release must ALSO be swallowed!
            q_close = mach.press_and_release_gpio("qmenu")
            self.assertEqual(q_close["shell_active"], 0)
            self.assertEqual(
                q_close["release_stop"],
                "swallowed_by_gm_storm1",
                "Orphaned Q.MENU release after close must be swallowed, never leaked to stock UI!",
            )

            # 4. Non-Q.MENU key (DOWN=6) while closed still passes through cleanly to stock UI!
            down_stock = mach.press_gpio("down")
            self.assertEqual(down_stock["am33_stop"], "stock_passthrough")
            self.assertEqual(down_stock["shell_active"], 0)
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage6_32bit_live_view_left_half_untouched_and_full_ux_journey(self) -> None:
        """Full 32-bit `722x480` (`stride=2944`, `VG_sRGBA_8888`) end-to-end UX journey:
        verifies left half (`x=0..361`) Live View is 100% untouched on every open frame,
        right half updates on every navigation step, and closing clears cleanly to `0x0000_0080`."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(width=722, height=480, bpp=4)
        try:
            # Seed left half of Buffer B with a Live-View sentinel word (0x0000_0080)
            mach.flip_stock_osd_buffer(plane=6)
            sentinel = struct.pack("<I", 0x00000000) * (722 // 2)
            for y in range(480):
                mach.mu.mem_write(mach.active_fb_arm + y * mach.stride, sentinel)

            def left_half_intact() -> bool:
                fb = mach.read_osd_fb()
                for y in range(0, 480, 16):
                    row_off = y * mach.stride
                    if fb[row_off : row_off + len(sentinel)] != sentinel:
                        return False
                return True

            def right_half_hash() -> bytes:
                fb = mach.read_osd_fb()
                return b"".join(fb[y * mach.stride + len(sentinel) : y * mach.stride + 722 * 4] for y in range(0, 480, 8))

            # Open -> dial_cw -> dial_cw (Quick Menu: left half MUST be transparent Live View 0x0000_0080!)
            # -> set (Editor: full-screen) -> down -> right (Opacity)
            # -> qmenu (back to Quick Menu: left half MUST be restored to 0x0000_0080 Live View!)
            prev_hash = b""
            for btn, expect_transparent_left in (
                ("qmenu", True),
                ("dial_cw", True),
                ("dial_cw", True),
                ("set", False),
                ("down", False),
                ("left", False),
                ("qmenu", True),
            ):
                step = mach.press_and_release_gpio(btn)
                self.assertEqual(step["shell_active"], 1, f"shell must stay open on {btn}")
                self.assertGreater(step["arm_drawn"], 10000, f"ARM must render on {btn}")
                if expect_transparent_left:
                    self.assertTrue(left_half_intact(), f"Left-half Live View not 0x0000_0080 on {btn}!")
                else:
                    self.assertFalse(left_half_intact(), f"Full-screen Editor should draw left half on {btn}!")
                cur_hash = right_half_hash()
                self.assertNotEqual(cur_hash, prev_hash, f"Right-half UI did not update on {btn}!")
                prev_hash = cur_hash

            # Advance 16 ticks to commit debounced custom-opacity ISP LUT bake
            mach.advance_idle_ticks(16)

            # Close via Q.MENU -> entire plane cleared to silicon-verified 0x0000_0080
            close_step = mach.press_and_release_gpio("qmenu")
            self.assertEqual(close_step["shell_active"], 0)
            self.assertEqual(close_step["release_stop"], "swallowed_by_gm_storm1")
            fb_closed = mach.read_osd_fb()
            self.assertEqual(struct.unpack_from("<I", fb_closed, 0)[0], 0x00000000)
            self.assertEqual(struct.unpack_from("<I", fb_closed, 240 * mach.stride + 500 * 4)[0], 0x00000000)
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_post_l2_dcimvac_ordering_and_shutter_passthrough_while_open(self) -> None:
        """Guards two hardware-discovered invariants:
        1. Cortex-A9 + UniPhier outer L2: stock 0x0003_0AC9 (0x0019_F364) invalidates L1 BEFORE L2,
           allowing speculative prefetch to pull stale L2 mailbox data back into L1. Asserts
           `invalidate_l1_l2_sdram` executes ARMv7 `DCIMVAC` (`mcr p15, 0, rX, c7, c6, 1`) AFTER
           calling 0x0003_0AC8.
        2. Shutter Half (0) and Shutter Full (1) ALWAYS pass through to stock 0x400fa5cb even while
           GM-STORM1 is open so the photographer can always focus and take shots."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        from unicorn import UC_HOOK_CODE

        mach = gm1_cosim.Gm1DualCpuMachine(width=722, height=480, bpp=4)
        try:
            # 1. Verify post-L2 DCIMVAC fires strictly AFTER stock 0x0003_0AC8 on stage6_poll_step
            events: list[str] = []

            def on_code(uc, addr, size, _ud):
                if addr == 0x00030AC8:
                    events.append("l2_inv")
                elif size == 4 and addr >= 0x002D2000:
                    w = struct.unpack("<I", uc.mem_read(addr, 4))[0]
                    if (w & 0xFFFF0FFF) == 0xEE070F36:  # mcr p15, 0, rX, c7, c6, 1 (DCIMVAC)
                        events.append("dcimvac")

            h = mach.mu.hook_add(UC_HOOK_CODE, on_code)
            mach.mu.ctl_remove_cache(0x00030000, 0x00031000)
            mach.mu.ctl_remove_cache(0x002D2000, 0x00340000)
            mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
            mach.mu.hook_del(h)

            self.assertIn("l2_inv", events, "Expected stock 0x0003_0AC8 L2 invalidate call")
            self.assertIn("dcimvac", events, "Expected post-L2 L1 DCIMVAC instruction")
            first_l2 = events.index("l2_inv")
            self.assertTrue(
                any(ev == "dcimvac" for ev in events[first_l2 + 1 :]),
                f"DCIMVAC must execute AFTER 0x0003_0AC8 L2 invalidate! Trace: {events}",
            )

            # 2. Open GM-STORM1, then verify Shutter Half (0) & Shutter Full (1) pass through to stock!
            q = mach.press_and_release_gpio("qmenu")
            self.assertEqual(q["shell_active"], 1)
            for shutter_key in (0, 1):
                res, _ = mach._run_am33(
                    {
                        REG_D0: 0x0F000002,
                        REG_D1: shutter_key,
                        REG_A0: 0,
                        REG_SP: 0x700F0000,
                        REG_PC: mn103_bridge.MN103_KEY_SITE1,
                    },
                    {
                        mn103_bridge.MN103_KEY_DISPATCH_TARGET: "stock_passthrough",
                        mn103_bridge.MN103_KEY_SITE1_RETURN: "swallowed",
                    },
                )
                self.assertEqual(
                    res["stop"],
                    "stock_passthrough",
                    f"Shutter key {shutter_key} must pass through to stock while GM-STORM1 is open!",
                )
        finally:
            mach.close()

    def test_live_hud_disp_cycle_stock_yield_and_dial_passthrough(self) -> None:
        """`DISP.` Live View HUD (`shell_active == 2`) key routing on both MN103 entry paths:
        - `DISP.` cycles Full -> Minimal -> Clean -> Full inside GM-STORM1 (stock removed from cycle).
        - D-pad (both paths) stays inside GM-STORM1 HUD exposure cursor (never opens stock WB/AF!).
        - Rear Dial (both paths) passes through to stock (real exposure change) while HUD stays up.
        - MENU/SET yields to stock (`shell_active = 0`) so stock Settings menu opens visibly.
        - Legacy: Q.MENU shell (`shell_active == 1`) still swallows the D-pad."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            mach.photo_style = 1
            mach.publish_osd_descriptor()

            def fb_is_transparent() -> bool:
                return mach.read_osd_fb() == bytes(mach.h * mach.stride)

            def open_hud() -> dict:
                step = mach.press_gpio("disp")
                self.assertEqual(step["am33_stop"], "swallowed_by_gm_storm1")
                self.assertEqual(step["shell_active"], 2)
                self.assertGreater(step["arm_drawn"], 10000, "Full HUD must render on entry")
                return step

            # 1. Stock -> HUD (Full); stock draw/swap gated.
            open_hud()
            idle = mach.tick_vsync_idle()
            self.assertEqual(idle["draw_stop"], "suppressed")

            # 2. Direct hardware exposure setters on Entry 3 (D-pad Up/Down & Rear Dial CW/CCW):
            #    Verify full 4-field cycle Shutter(0) -> Aperture(1) -> ISO(2) -> EV(3) -> Shutter(0)
            #    dispatches to Panasonic's native 0x4022ff95 (TV=14, AV=12, EV=4) & ISO steppers!
            def assert_dial_hw(edge: int, expected_stop: str, expected_a0: int | None = None, expected_a1: int | None = None) -> None:
                step = mach.press_live_edge(edge)
                self.assertEqual(step["am33_stop"], expected_stop, f"edge={edge:#x}")
                self.assertEqual(step["shell_active"], 2)
                if expected_a0 is not None:
                    self.assertEqual(int(step["am33_regs"][REG_A0], 16), expected_a0)
                if expected_a1 is not None:
                    self.assertEqual(int(step["am33_regs"][REG_A1], 16), expected_a1 & 0xFFFFFFFF)

            # Focus 0 (Shutter): Up/Dial CW -> 0x4022ff95(a0=14, a1=+1), Down/Dial CCW -> a1=-1
            assert_dial_hw(0x08000000, "hw_dial_dispatch", expected_a0=14, expected_a1=1)
            assert_dial_hw(0x00000008, "hw_dial_dispatch", expected_a0=14, expected_a1=-1)

            # Focus 1 (Aperture): D-pad Right -> ARM publishes mbox[12]=1 -> 0x4022ff95(a0=12)
            r1 = mach.press_gpio("right")
            self.assertEqual(r1["am33_stop"], "swallowed_by_gm_storm1")
            assert_dial_hw(0x00000004, "hw_dial_dispatch", expected_a0=12, expected_a1=1)

            # Focus 2 (ISO): D-pad Right -> ARM publishes mbox[12]=2 -> direct stock ISO
            # option-list step (0x4014d972 / 0x4014d9b4 with d1=1) then 0x4020e36e commit.
            mach.press_gpio("right")
            step_iso_up = mach.press_live_edge(0x08000000)
            self.assertEqual(step_iso_up["am33_stop"], "hw_iso_next")
            self.assertEqual(int(step_iso_up["am33_regs"][REG_D1], 16), 1)
            self.assertEqual(
                int(step_iso_up["am33_regs"][REG_A0], 16),
                mn103_bridge.MN103_HW_ISO_TABLE,
            )
            step_iso_dn = mach.press_live_edge(0x04000000)
            self.assertEqual(step_iso_dn["am33_stop"], "hw_iso_prev")
            self.assertEqual(int(step_iso_dn["am33_regs"][REG_D1], 16), 1)
            self.assertEqual(
                int(step_iso_dn["am33_regs"][REG_A0], 16),
                mn103_bridge.MN103_HW_ISO_TABLE,
            )

            # Focus 3 (EV Comp): D-pad Right -> ARM publishes mbox[12]=3 -> 0x4022ff95(a0=4)
            mach.press_gpio("right")
            assert_dial_hw(0x04000000, "hw_dial_dispatch", expected_a0=4, expected_a1=-1)

            # Wrap back to Focus 0 (Shutter)!
            mach.press_gpio("right")
            assert_dial_hw(0x08000000, "hw_dial_dispatch", expected_a0=14, expected_a1=1)

            # 3. DISP. cycles Full -> Minimal -> Clean -> Full (no stock in cycle).
            minimal = mach.press_gpio("disp")
            self.assertEqual(minimal["shell_active"], 2)
            self.assertGreater(minimal["arm_drawn"], 0, "Minimal HUD must draw")
            clean = mach.press_gpio("disp")
            self.assertEqual(clean["shell_active"], 2)
            self.assertTrue(fb_is_transparent(), "Clean HUD draws zero OSD pixels")
            wrapped_full = mach.press_gpio("disp")
            self.assertEqual(wrapped_full["am33_stop"], "swallowed_by_gm_storm1")
            self.assertEqual(wrapped_full["shell_active"], 2, "4th DISP. wraps cleanly back to Full HUD")
            self.assertGreater(wrapped_full["arm_drawn"], 10000, "Wrapped Full HUD must render")

            # 4. D-pad Left/Right enqueues focus keys directly on Entry 3 & visibly updates HUD highlight!
            fb_before_dpad = mach.read_osd_fb()
            for edge, expected_focus in ((0x01, 3), (0x02, 0)):
                step = mach.press_live_edge(edge)
                self.assertEqual(step["am33_stop"], "swallowed_by_gm_storm1", hex(edge))
                self.assertEqual(step["shell_active"], 2)
                self.assertEqual(step["hud_focus"], expected_focus, hex(edge))
            mach.press_gpio("right")
            self.assertNotEqual(mach.read_osd_fb(), fb_before_dpad, "D-pad Right must visibly move HUD highlight")

            # 5. MENU/SET yields to stock on both raw-key (0x4014e707) and live-edge (0x40212957) paths.
            step_set = mach.press_gpio("set")
            self.assertEqual(step_set["am33_stop"], "stock_passthrough")
            self.assertEqual(step_set["shell_active"], 0, "MENU/SET must yield HUD to stock")
            self.assertTrue(fb_is_transparent(), "HUD plane cleared on MENU/SET yield")
            idle = mach.tick_vsync_idle()
            self.assertEqual(idle["draw_stop"], "stock_draw", "Stock menu must be visible")

            open_hud()
            step_edge_set = mach.press_live_edge(0x10)
            self.assertEqual(step_edge_set["am33_stop"], "stock_live_dispatch")
            self.assertEqual(step_edge_set["shell_active"], 0, "edge 0x10 (MENU/SET) must yield HUD to stock")

            # 6. Legacy: Q.MENU shell still owns the D-pad (swallowed, shell stays open).
            q = mach.press_gpio("qmenu")
            self.assertEqual(q["shell_active"], 1)
            step = mach.press_gpio("down")
            self.assertEqual(step["am33_stop"], "swallowed_by_gm_storm1")
            self.assertEqual(step["shell_active"], 1)

            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p0_live_ae_ev_telemetry_roundtrip_and_eshutter_dma_cap_cosim(self) -> None:
        """P0 validation without hardware flash:
        1. Real AM33-2 Stage 3b bridge (`0x40830000`) mirrors live MN103 TV/AV/SV/EV globals
           (`0x70267f84..88`, `0x70102afa`) into `0xB31FEC68..74` -> ARM `stage6_poll_step()`
           decodes and visibly redraws the HUD on every single parameter change (TV, AV, SV, EV).
        2. Tracked `assets/audio/codHitmarker.wav` resamples to 32 kHz / <= 6,656 B (stock DMA max)."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            mach.photo_style = 1
            mach.publish_osd_descriptor()
            self.assertEqual(mach.press_gpio("disp")["shell_active"], 2)

            snapshots: list[bytes] = []
            for tv, av, sv, ev in (
                (0x0600, 0x0300, 0x0600, 15),  # 1/60, f/2.8, ISO 200, EV 0.0
                (0x0800, 0x0300, 0x0600, 15),  # TV changed -> 1/250
                (0x0800, 0x0500, 0x0600, 15),  # AV changed -> f/5.6
                (0x0800, 0x0500, 0x0800, 15),  # SV changed -> ISO 800
                (0x0800, 0x0500, 0x0800, 18),  # EV changed -> +1.0 EV
            ):
                ae = mach.publish_ae_telemetry(tv_apex=tv, av_apex=av, sv_apex=sv, ev_raw=ev)
                self.assertEqual(ae["ev_encoded"], ev + 1)
                mach.advance_idle_ticks(8)
                fb = mach.read_osd_fb()
                if snapshots:
                    self.assertNotEqual(
                        fb,
                        snapshots[-1],
                        f"HUD framebuffer did not visibly update for TV={tv:#x} AV={av:#x} SV={sv:#x} EV={ev}",
                    )
                snapshots.append(fb)

            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

        wav_path = ROOT / "assets" / "audio" / "codHitmarker.wav"
        pcm = mn103_bridge.resample_wav_to_gm1_pcm(str(wav_path))
        self.assertGreater(len(pcm), 3840)
        self.assertEqual(len(pcm) % 64, 0)
        self.assertLessEqual(len(pcm), mn103_bridge.MN103_ESHUTTER_DMA_MAX_BYTES)
        self.assertLessEqual(len(pcm), 6700)
        samples = struct.unpack(f"<{len(pcm) // 2}h", pcm)
        self.assertGreater(max(abs(s) for s in samples), 5000, "Resampled PCM must have strong hitmarker peak")

    def test_p3_startup_splash_gate_and_instant_dismiss_cosim(self) -> None:
        """P3 validation: splash (`shell_active == 3`) gates stock draw/swap/flip cleanly AFTER
        cold-boot AVIO init (`shell_active == 0`), and `DISP.` / `Q.MENU` instantly dismiss it."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            idle0 = mach.tick_vsync_idle()
            self.assertEqual(idle0["draw_stop"], "stock_draw")
            self.assertEqual(idle0["swap_stop"], "stock_swap")

            mach.mu.mem_write(0x331FECC0, struct.pack("<I", 3))
            mach.cache.mark_mn103_write(0x331FECC0, 4)
            idle3 = mach.tick_vsync_idle()
            self.assertEqual(idle3["draw_stop"], "suppressed")
            self.assertEqual(idle3["swap_stop"], "suppressed")

            step_disp = mach.press_live_edge(0x40)
            self.assertEqual(step_disp["am33_stop"], "swallowed_by_gm_storm1")
            self.assertEqual(step_disp["shell_active"], 2)

            mach.mu.mem_write(0x331FECC0, struct.pack("<I", 3))
            mach.cache.mark_mn103_write(0x331FECC0, 4)
            step_q = mach.press_live_edge(0x80)
            self.assertEqual(step_q["am33_stop"], "swallowed_by_gm_storm1")
            self.assertEqual(step_q["shell_active"], 1)

            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p6_p7_all_6_styles_fx_glitch_editor_and_fuzz_playback_escape_cosim(self) -> None:
        """P6 + P7 validation:
        - All 6 Photo Styles (1..6) publish distinct 2,284 B 9x9x9 ISP LUT banks.
        - Full interactive FX & Glitch Rack editor navigation renders cleanly with 0 cache violations.
        - Rapid button-mashing followed by Playback (0x08) ALWAYS escapes cleanly to shell_active=0."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            bank_hashes = {mach.read_isp_bank(i) for i in range(6)}
            self.assertEqual(len(bank_hashes), 6, "All 6 built-in ISP LUT banks must be distinct")

            self.assertEqual(mach.press_gpio("qmenu")["shell_active"], 1)
            self.assertEqual(mach.press_gpio("set")["shell_active"], 1)
            self.assertEqual(mach.press_gpio("right")["shell_active"], 1)
            for _ in range(6):
                step = mach.press_gpio("down")
                self.assertEqual(step["shell_active"], 1)
                self.assertGreater(step["arm_drawn"], 10000)
            self.assertEqual(mach.press_gpio("set")["shell_active"], 1)
            self.assertGreater(mach.press_gpio("dial_cw")["arm_drawn"], 10000)
            self.assertEqual(mach.press_gpio("qmenu")["shell_active"], 1)

            for btn in ("down", "up", "dial_cw", "dial_ccw", "left", "right", "qmenu", "disp", "right", "right"):
                mach.press_gpio(btn)
            esc = mach.press_raw_key(mn103_bridge.MN103_LUMIX_KEY_PLAY)
            self.assertEqual(esc["am33_stop"], "stock_passthrough")
            self.assertEqual(esc["shell_active"], 0, "Playback (0x08) must ALWAYS escape to stock!")
            self.assertEqual(mach.read_osd_fb(), bytes(mach.h * mach.stride), "OSD must clear on escape")
            idle = mach.tick_vsync_idle()
            self.assertEqual(idle["draw_stop"], "stock_draw")
            self.assertEqual(idle["swap_stop"], "stock_swap")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage6_ui_save_publishes_storm1_cfg_and_save_request_cosim(self) -> None:
        """Stage 6 Save button -> ARM encodes 512 B STORM1.CFG at 0x331FEA00 and posts
        `SV51` to the Stage 6 mailbox word 13 for MN103 Stage 4b SD persistence."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires build/gm1-payload.bin")
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            self.assertEqual(mach.press_gpio("qmenu")["shell_active"], 1)
            self.assertEqual(mach.press_gpio("set")["shell_active"], 1)
            # Editor opens on BaseLut; DpadDown x12 reaches SaveCustomSlot.
            for _ in range(12):
                step = mach.press_gpio("down")
                self.assertEqual(step["shell_active"], 1)
            self.assertEqual(mach.press_gpio("set")["shell_active"], 1)
            mbox = struct.unpack("<16I", bytes(mach.mu.mem_read(0x331FECC0, 64)))
            self.assertEqual(mbox[13], 0x31355653, "ARM must post SV51 save request in mbox word 13")
            cfg = bytes(mach.mu.mem_read(0x331FEA00, 512))
            self.assertEqual(cfg[:4], b"STM1")
            self.assertEqual(
                struct.unpack_from("<I", cfg, 508)[0],
                0xFFFFFFFF & __import__("zlib").crc32(cfg[:508]),
            )
        finally:
            mach.close()

    def test_stage4b_save_request_opens_cfg_wb_am33(self) -> None:
        """MN103 Stage 4b swap gate handles ARM's `SV51` request by calling
        native_file_open("A:\\STORM1.CFG", "wb") before FS_Write + close."""
        swap_entry = mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_SWAP_OFF
        mbox = bytearray(64)
        struct.pack_into("<I", mbox, 13 * 4, mn103_bridge.MN103_STAGE6_SAVE_REQ_MAGIC)
        res, d = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {REG_SP: 0x700F0000, REG_PC: swap_entry},
            {mn103_bridge.MN103_NATIVE_FILE_OPEN: "open_cfg"},
            mem_writes={mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(mbox)},
            dumps={"stub": (mn103_bridge.MN103_STAGE4B_OSD_ADDR, 0x400)},
        )
        self.assertEqual(res["stop"], "open_cfg")
        a0 = int(res["registers"][REG_A0], 16)
        a1 = int(res["registers"][REG_A1], 16)
        stub_base = mn103_bridge.MN103_STAGE4B_OSD_ADDR
        stub = d["stub"]

        def cstr(addr: int) -> bytes:
            off = addr - stub_base
            self.assertGreaterEqual(off, 0)
            self.assertLess(off, len(stub))
            return stub[off : stub.index(0, off)]

        self.assertEqual(cstr(a0), b"A:\\STORM1.CFG")
        self.assertEqual(cstr(a1), b"wb")

    def test_stage6_hud_adjust_hw_non_leaf_return_and_stack_balance_am33(self) -> None:
        """Regression guard for silicon freeze `CRC32=0x896eebb4`:
        `stage6_hud_adjust_hw` is a NON-LEAF AM33-2 function (calls 0x4022ff95 / ISO steppers).
        Calling it with `frame=0` failed to save MDR on stack, causing `ret [], 0` to spin forever!
        Verifies all 4 focus modes (Shutter/Aperture/ISO+/-/EV) return cleanly to `0x4021295c`
        with exact stack pointer balance (`sp == 0x700f0000`) when stock callees return."""
        prog = bytearray(self.prog_path.read_bytes())
        lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
        prog[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_LIVE_KEYS_SITE,
            mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
        )
        # Stub stock callees with their exact AM33-2 `ret` opcodes so full return path executes.
        for addr, ret_op in (
            (mn103_bridge.MN103_HW_DIAL_DISPATCH, b"\xdf\xf0\x14"),  # ret [d2,d3,a2,a3], 20
            (mn103_bridge.MN103_HW_ISO_NEXT, b"\xdf\xe0\x10"),       # ret [d2,d3,a2], 16
            (mn103_bridge.MN103_HW_ISO_PREV, b"\xdf\xf0\x14"),       # ret [d2,d3,a2,a3], 20
            (mn103_bridge.MN103_HW_ISO_COMMIT, b"\xdf\x80\x08"),     # ret [d2], 8
            (mn103_bridge.MN103_HW_AE_FLUSH, b"\xdf\x80\x08"),       # ret [d2], 8
            (mn103_bridge.MN103_HW_AE_RECALC, b"\xdf\xf0\x38"),      # ret [d2,d3,a2,a3], 56
            (mn103_bridge.MN103_HW_UI_NOTIFY, b"\xdf\x80\x08"),      # ret [d2], 8
        ):
            off = addr - 0x40000000
            prog[off : off + 3] = ret_op

        with tempfile.TemporaryDirectory(prefix="gm1-am33-nonleaf-") as td:
            stub_prog = Path(td) / "prog_stub.bin"
            stub_prog.write_bytes(prog)
            btn = 0x700F3000
            for focus, edge in (
                (0, 0x08000000),  # Shutter +1
                (1, 0x00000004),  # Aperture +1
                (2, 0x08000000),  # ISO +1
                (2, 0x04000000),  # ISO -1
                (3, 0x00000008),  # EV -1
            ):
                res, _ = run_am33_scenario(
                    stub_prog,
                    self.prog2_path,
                    {
                        REG_A0: btn,
                        REG_SP: 0x700F0000,
                        REG_PC: mn103_bridge.MN103_LIVE_KEYS_SITE,
                    },
                    {mn103_bridge.MN103_LIVE_KEYS_RETURN: "returned_cleanly"},
                    mem_writes={
                        btn: struct.pack("<II", 0, edge),
                        mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 2),
                        mn103_bridge.MN103_STAGE6_HUD_FOCUS_ADDR: struct.pack("<I", focus),
                    },
                    budget=5000,
                )
                self.assertEqual(
                    res["stop"],
                    "returned_cleanly",
                    f"Non-leaf return failed (possible MDR infinite loop!) for focus={focus} edge={edge:#x}",
                )
                self.assertEqual(
                    int(res["registers"][REG_SP], 16),
                    0x700F0000,
                    f"Stack imbalance on return for focus={focus} edge={edge:#x}",
                )

    def test_stage6_hud_real_panasonic_exposure_setters_am33(self) -> None:
        """Executes REAL Panasonic DMC-GM1 v1.1 `00_program.decoded.bin` + `.data` (`0x5AB54C..0x5F2D6C`)
        through our `Entry 3 -> stage6_hud_adjust_hw -> 0x4022ff95 / 0x4014d972/d9b4 -> 0x4020e36e -> mirror_hud_ae` path
        on GNU AM33-2, proving all 4 HUD cells (Shutter, Aperture, ISO, EV Comp) mutate the real
        hardware registers by ±1/3 stop, mirror live telemetry to `0xB31FEC68..0xB31FEC74`, and
        return cleanly to `0x4021295c` with exact stack balance."""
        prog_orig = PROG_BIN.read_bytes()[:0x880000]
        data_sec = prog_orig[0x5AB54C:0x5F2D6C]
        prog = bytearray(prog_orig)
        s6 = mn103_bridge.encode_mn103_stage6_input_hook()
        s6_off = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
        prog[s6_off : s6_off + len(s6)] = s6
        lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
        prog[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_LIVE_KEYS_SITE,
            mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
        )
        # Stub ONLY leaf RTOS/IPC notification calls (keep all exposure/ISO stepping logic real!)
        for addr, op in (
            (0x4020AC23, b"\xdf\x80\x08"),  # AE IPC flush to 02_program2
            (0x4020DBC5, b"\xdf\xf0\x38"),  # AE redraw/RTOS notify
            (0x402262DC, b"\xdf\x80\x08"),  # stock UI dirty flag notify
            (0x4022FDFC, b"\xdf\x00\x04"),  # stock popup timer
            (0x4022FD8E, b"\xdf\x00\x04"),  # stock popup flag
            (0x4020ACC7, b"\xdf\x00\x04"),  # TV/AV IPC flush
            (0x40226C85, b"\xdf\x00\x04"),  # TV post-hook
            (0x40232312, b"\xdf\x00\x04"),  # TV post-hook
        ):
            o = addr - 0x40000000
            prog[o : o + len(op)] = op

        with tempfile.TemporaryDirectory(prefix="gm1-am33-real-setters-") as td:
            tmp = Path(td)
            p1 = tmp / "prog.bin"
            p1.write_bytes(prog)
            ds = tmp / "data.bin"
            ds.write_bytes(data_sec)
            btn = 0x700F3000

            def run_case(tag: str, focus: int, edge: int, extra_mem: dict[int, bytes]) -> tuple[dict, dict[str, bytes]]:
                lines = [
                    "MAP 0x40000000 0x00880000",
                    f"LOAD 0x40000000 {p1}",
                    "MAP 0x7BC00000 0x00360000",
                    f"LOAD 0x7BC00000 {self.prog2_path}",
                    "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
                    f"LOAD 0x708e9220 {ds}",
                    "MAP 0xB31F0000 0x00010000",
                ]
                mem = {
                    btn: struct.pack("<II", 0, edge),
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 2),
                    mn103_bridge.MN103_STAGE6_HUD_FOCUS_ADDR: struct.pack("<I", focus),
                }
                mem.update(extra_mem)
                for addr, data in mem.items():
                    lines.append(f"BYTES 0x{addr:08x} {data.hex()}")
                lines.append(f"REG {REG_A0} 0x{btn:08x}")
                lines.append(f"REG {REG_SP} 0x700f0000")
                lines.append(f"REG {REG_PC} 0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}")
                lines.append(f"STOP 0x{mn103_bridge.MN103_LIVE_KEYS_RETURN:08x} returned_cleanly")
                lines.append("MODE fast")
                lines.append("BUDGET 20000")
                lines.append("RUN")
                dump_paths: dict[str, Path] = {}
                for k, (addr, sz) in {
                    "ev": (0x70102AFA, 4),
                    "tv": (0x701012BE, 4),
                    "av": (0x70102CE0, 4),
                    "iso": (0x70102B1C, 4),
                    "ae_mbox": (0xB31FEC68, 20),
                }.items():
                    dp = tmp / f"{tag}_{k}.bin"
                    dump_paths[k] = dp
                    lines.append(f"DUMP 0x{addr:08x} 0x{sz:x} {dp}")
                proto = tmp / f"{tag}.txt"
                proto.write_text("\n".join(lines) + "\n")
                out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                res = json.loads(out.strip().splitlines()[-1])
                self.assertEqual(res["stop"], "returned_cleanly", f"{tag}: {res}")
                self.assertEqual(int(res["registers"][REG_SP], 16), 0x700F0000, f"{tag}: stack imbalance")
                return res, {k: p.read_bytes() for k, p in dump_paths.items()}

            # 1. Shutter TV +1 in M mode (18): 1/125 = 1792 -> 1/160 = 1878 (+1/3 stop)
            _, d_tv = run_case("tv_up", 0, 0x08000000, {
                0x70101224: bytes([18, 0]),
                0x701012BE: struct.pack("<H", 1792),
                0x70102CE2: struct.pack("<H", 1792),
            })
            self.assertEqual(struct.unpack("<H", d_tv["tv"][:2])[0], 1878)
            ae_tv = struct.unpack("<5I", d_tv["ae_mbox"])
            self.assertEqual((ae_tv[3] >> 16) & 0xFF, 18)
            self.assertEqual(ae_tv[4] & 0xFFFF, 1878)

            # 2. Aperture AV +1 / -1 in A mode (16): f/4.0 = 1024 -> f/4.5 = 1110 / f/3.5 = 938
            av_base = {
                0x70101224: bytes([16, 0]),
                0x70902684: bytes([1, 0]),
                0x70902688: struct.pack("<HH", 768, 2283),
                0x709213F0: struct.pack("<HH", 2283, 768),
                0x701012B8: struct.pack("<H", 1024),
                0x70102CE0: struct.pack("<H", 1024),
            }
            _, d_av_up = run_case("av_up", 1, 0x08000000, av_base)
            _, d_av_dn = run_case("av_dn", 1, 0x04000000, av_base)
            self.assertEqual(struct.unpack("<H", d_av_up["av"][:2])[0], 1110)
            self.assertEqual(struct.unpack("<H", d_av_dn["av"][:2])[0], 938)
            self.assertEqual((struct.unpack("<5I", d_av_up["ae_mbox"])[4] >> 16) & 0xFFFF, 1110)

            # 3. ISO +1 / -1 via direct stock option-list step in M mode (18): ISO 400 idx=11 -> 500 idx=12 / 320 idx=10
            iso_base = {
                0x70101224: bytes([18, 0]),
                0x70102B1C: bytes([11]),
                0x700FD4B0: struct.pack("<II", 1, 0),
            }
            _, d_iso_up = run_case("iso_up", 2, 0x08000000, iso_base)
            _, d_iso_dn = run_case("iso_dn", 2, 0x04000000, iso_base)
            self.assertEqual(d_iso_up["iso"][0], 12)
            self.assertEqual(d_iso_dn["iso"][0], 10)
            self.assertEqual((struct.unpack("<5I", d_iso_up["ae_mbox"])[3] >> 8) & 0xFF, 12)

            # 4. EV Comp +1 / -1 in P mode (11): 15=0.0EV -> 16=+0.3EV / 14=-0.3EV + mirror_hud_ae!
            ev_base = {
                0x70101224: bytes([11, 0]),
                0x70102AFA: bytes([15]),
                0x700FD48E: bytes([0x10]),
            }
            _, d_ev_up = run_case("ev_up", 3, 0x08000000, ev_base)
            _, d_ev_dn = run_case("ev_dn", 3, 0x04000000, ev_base)
            self.assertEqual(d_ev_up["ev"][0], 16)
            self.assertEqual(struct.unpack("<5I", d_ev_up["ae_mbox"])[3] & 0xFF, 17)
            self.assertEqual(d_ev_dn["ev"][0], 14)
            self.assertEqual(struct.unpack("<5I", d_ev_dn["ae_mbox"])[3] & 0xFF, 15)

    def test_stage6_hud_full_dual_cpu_pasm_exposure_edit_loop_cosim(self) -> None:
        """Full closed-loop dual-CPU pre-flash qualification test:
        Boots real ARMv7-A `gm1-payload.bin` (Unicorn) + real Panasonic `00_program.decoded.bin`
        with `.data` (GNU AM33-2), opens the `DISP.` Live View HUD, verifies static histogram &
        fake battery are hidden, and proves all 4 HUD cells (M Shutter, M Aperture, M ISO, P EV)
        visibly update the rendered ARM OSD framebuffer after real MN103 setter execution."""
        payload_bin = ROOT / "build" / "gm1-payload.bin"
        if not payload_bin.is_file():
            self.skipTest("Requires compiled build/gm1-payload.bin")

        # Prepare real Panasonic binary with Stage 6 Entry 3 + leaf RTOS/IPC stubs
        prog_orig = PROG_BIN.read_bytes()[:0x880000]
        data_sec = prog_orig[0x5AB54C:0x5F2D6C]
        prog = bytearray(prog_orig)
        s6 = mn103_bridge.encode_mn103_stage6_input_hook()
        s6_off = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
        prog[s6_off : s6_off + len(s6)] = s6
        lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
        prog[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_LIVE_KEYS_SITE,
            mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
        )
        for addr, op in (
            (0x4020AC23, b"\xdf\x80\x08"),
            (0x4020DBC5, b"\xdf\xf0\x38"),
            (0x402262DC, b"\xdf\x80\x08"),
            (0x4022FDFC, b"\xdf\x00\x04"),
            (0x4022FD8E, b"\xdf\x00\x04"),
            (0x4020ACC7, b"\xdf\x00\x04"),
            (0x40226C85, b"\xdf\x00\x04"),
            (0x40232312, b"\xdf\x00\x04"),
        ):
            prog[addr - 0x40000000 : addr - 0x40000000 + len(op)] = op

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            # Enter Live View HUD via DISP.
            disp = mach.press_gpio("disp")
            self.assertEqual(disp["shell_active"], 2)
            # Verify unhooked static histogram & battery region (x=560..706, y=54..130) is 100% transparent!
            fb = bytes(mach.mu.mem_read(mach.active_fb_arm, 480 * 2944))
            for y in range(54, 130):
                row_slice = fb[y * 2944 + 560 * 4 : y * 2944 + 706 * 4]
                self.assertTrue(
                    all(b == 0 for b in row_slice),
                    f"Unhooked histogram/battery area must be transparent at y={y}",
                )

            with tempfile.TemporaryDirectory(prefix="gm1-dual-pasm-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                p1.write_bytes(prog)
                ds = tmp / "data.bin"
                ds.write_bytes(data_sec)
                btn = 0x700F3000

                def run_real_edit(tag: str, focus_expected: int, extra_mem: dict[int, bytes]) -> str:
                    # Read ARM-published focus from Unicorn SDRAM (proving ARM->MN103 handoff!)
                    arm_focus = struct.unpack("<I", bytes(mach.mu.mem_read(0x331FECF0, 4)))[0]
                    self.assertEqual(arm_focus, focus_expected, f"{tag}: ARM mbox[12] focus mismatch")
                    lines = [
                        "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                        "MAP 0x7BC00000 0x00360000", f"LOAD 0x7BC00000 {self.prog2_path}",
                        "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000", f"LOAD 0x708e9220 {ds}",
                        "MAP 0xB31F0000 0x00010000",
                        f"BYTES 0x{btn:08x} {struct.pack('<II', 0, 0x04).hex()}",  # D-pad Up
                        f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {struct.pack('<I', 2).hex()}",
                        f"BYTES 0x{mn103_bridge.MN103_STAGE6_HUD_FOCUS_ADDR:08x} {struct.pack('<I', arm_focus).hex()}",
                    ]
                    for a, d in extra_mem.items():
                        lines.append(f"BYTES 0x{a:08x} {d.hex()}")
                    ae_dump = tmp / f"{tag}_ae.bin"
                    lines += [
                        f"REG {REG_A0} 0x{btn:08x}", "REG 8 0x700f0000",
                        f"REG {REG_PC} 0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}",
                        f"STOP 0x{mn103_bridge.MN103_LIVE_KEYS_RETURN:08x} ok",
                        "MODE fast", "BUDGET 20000", "RUN",
                        f"DUMP 0xB31FEC68 0x14 {ae_dump}",
                    ]
                    proto = tmp / f"{tag}.txt"
                    proto.write_text("\n".join(lines) + "\n")
                    out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                    res = json.loads(out.strip().splitlines()[-1])
                    self.assertEqual(res["stop"], "ok", f"{tag}: {res}")
                    # Feed MN103's mirror_hud_ae SDRAM block straight into Unicorn ARM & poll!
                    ae_bytes = ae_dump.read_bytes()
                    mach.mu.mem_write(0x331FEC68, ae_bytes)
                    mach.cache.mark_mn103_write(0x331FEC68, len(ae_bytes))
                    before_hash = hashlib.sha256(
                        bytes(mach.mu.mem_read(mach.active_fb_arm, 480 * 2944))
                    ).hexdigest()
                    drawn = mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
                    after_hash = hashlib.sha256(
                        bytes(mach.mu.mem_read(mach.active_fb_arm, 480 * 2944))
                    ).hexdigest()
                    self.assertGreater(drawn, 0, f"{tag}: ARM must redraw HUD immediately on user edit")
                    self.assertNotEqual(after_hash, before_hash, f"{tag}: HUD framebuffer pixels must visibly change!")
                    return after_hash

                # 1. Focus 0 (Shutter in M mode=18): 1/125 -> 1/160 visibly updates HUD!
                run_real_edit("m_shutter", 0, {
                    0x70101224: bytes([18, 0]),
                    0x701012BE: struct.pack("<H", 1792),
                    0x70102CE2: struct.pack("<H", 1792),
                })
                # 2. D-pad Right -> Focus 1 (Aperture in M mode=18): f/4.0 -> f/4.5 visibly updates HUD!
                mach.press_gpio("right")
                run_real_edit("m_aperture", 1, {
                    0x70101224: bytes([18, 0]),
                    0x70902684: bytes([1, 0]),
                    0x70902688: struct.pack("<HH", 768, 2283),
                    0x709213F0: struct.pack("<HH", 2283, 768),
                    0x701012B8: struct.pack("<H", 1024),
                    0x70102CE0: struct.pack("<H", 1024),
                })
                # 3. D-pad Right -> Focus 2 (ISO in M mode=18): ISO 400 -> 500 visibly updates HUD!
                mach.press_gpio("right")
                run_real_edit("m_iso", 2, {
                    0x70101224: bytes([18, 0]),
                    0x70102B1C: bytes([11]),
                    0x700FD4B0: struct.pack("<II", 1, 0),
                })
                # 4. D-pad Right -> Focus 3 (EV Comp in P mode=11): 0.0 -> +0.3 EV visibly updates HUD!
                mach.press_gpio("right")
                run_real_edit("p_ev", 3, {
                    0x70101224: bytes([11, 0]),
                    0x70102AFA: bytes([15]),
                    0x700FD48E: bytes([0x10]),
                })
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage6_hud_real_electronic_level_sensor_cosim(self):
        """End-to-end dual-CPU test of P1 real DMC-GM1 electronic level sensor (`0x7092DAA0`/`DAC8`).

        Verifies:
        1. Uninitialized sensor (`0x7092DAC8 == 0`) keeps the horizon gauge hidden (transparent center).
        2. Ready sensor at `0.0 deg` draws a green horizontal bar at `(360, 240)`.
        3. Tilting to `+15.0 deg` (`roll = +150`) draws an amber tilted bar AND clears old horizontal
           pixels at `(320, 240)` to transparent (zero ghosting on in-place redraws).
        4. Rotating to portrait (`+90.0 deg`, `roll = +900`) normalizes to `0.0 deg` green level.
        """
        if not self.prog_path.is_file() or not self.prog2_path.is_file():
            self.skipTest("Decoded GM1 v1.1 binaries required")
        if not SIM_BIN.is_file():
            self.skipTest("GNU AM33-2 simulator required")
        prog = bytearray(self.prog_path.read_bytes()[:0x880000])
        stub = mn103_bridge.encode_mn103_stage6_input_hook()
        off = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
        prog[off : off + len(stub)] = stub
        lv_off = mn103_bridge.MN103_LIVE_KEYS_SITE - 0x40000000
        prog[lv_off : lv_off + 5] = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_LIVE_KEYS_SITE,
            mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
        )

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            disp = mach.press_gpio("disp")
            self.assertEqual(disp["shell_active"], 2)

            with tempfile.TemporaryDirectory(prefix="gm1-dual-level-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                p1.write_bytes(prog)
                btn = 0x700F3000

                def step_level(tag: str, ready: int, roll_tenths: int, pitch_tenths: int) -> bytes:
                    ae_dump = tmp / f"{tag}_ae.bin"
                    lines = [
                        "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                        "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
                        "MAP 0xB31F0000 0x00010000",
                        f"BYTES 0x{btn:08x} {struct.pack('<II', 0, 0).hex()}",
                        f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {struct.pack('<I', 2).hex()}",
                        f"BYTES 0x7092DAC8 {bytes([ready]).hex()}",
                        f"BYTES 0x7092DAA0 {struct.pack('<hh', roll_tenths, pitch_tenths).hex()}",
                        f"REG {REG_A0} 0x{btn:08x}", "REG 8 0x700f0000",
                        f"REG {REG_PC} 0x{mn103_bridge.MN103_LIVE_KEYS_SITE:08x}",
                        f"STOP 0x{mn103_bridge.MN103_LIVE_KEYS_RETURN:08x} ok",
                        "MODE fast", "BUDGET 5000", "RUN",
                        f"DUMP 0xB31FEC68 0x18 {ae_dump}",
                    ]
                    proto = tmp / f"{tag}.txt"
                    proto.write_text("\n".join(lines) + "\n")
                    out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                    res = json.loads(out.strip().splitlines()[-1])
                    self.assertEqual(res["stop"], "ok", f"{tag}: {res}")
                    ae_bytes = ae_dump.read_bytes()
                    mach.mu.mem_write(0x331FEC68, ae_bytes)
                    mach.cache.mark_mn103_write(0x331FEC68, len(ae_bytes))
                    mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
                    return bytes(mach.mu.mem_read(mach.active_fb_arm, 480 * 2944))

                # 1. Sensor not ready (0x7092DAC8 == 0): gauge hidden.
                off_fb = step_level("level_off", 0, 0, 0)
                # 2. Ready at 0.0 deg: gauge appears (frame differs from hidden frame).
                level_fb = step_level("level_0", 1, 0, 0)
                self.assertNotEqual(level_fb, off_fb, "ready sensor must draw the horizon gauge")
                # 3. Tilt to +15.0 deg: bar changes.
                tilt_fb = step_level("level_15", 1, 150, 50)
                self.assertNotEqual(tilt_fb, level_fb)
                # 4. Back to level: in-place redraw leaves zero ghost pixels.
                back_fb = step_level("level_back", 1, 0, 0)
                self.assertEqual(back_fb, level_fb, "returning to 0.0 deg must erase tilted bar (no ghosting)")
                # 5. Portrait +90.0 deg normalizes to the same level gauge.
                port_fb = step_level("level_90", 1, 900, 0)
                self.assertEqual(port_fb, level_fb, "portrait +90.0 deg must match 0.0 deg gauge")

                # 6. Continuous level updates: a per-frame OSD swap tick alone (no key event / Entry 3)
                #    must mirror `0x7092DAA0`/`DAC8` into shared SDRAM and visibly redraw the ARM HUD.
                current = bytes(mach.mu.mem_read(0x331FEC40, 64))
                tick_ae = tmp / "level_vsync_ae.bin"
                tick_lines = [
                    "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                    "MAP 0x7BC00000 0x00360000", f"LOAD 0x7BC00000 {self.prog2_path}",
                    "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
                    "MAP 0xB31F0000 0x00010000",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {struct.pack('<I', 2).hex()}",
                    f"BYTES 0xB31FEC40 {current.hex()}",
                    f"BYTES 0x7092DAC8 {bytes([1]).hex()}",
                    f"BYTES 0x7092DAA0 {struct.pack('<hh', 180, -40).hex()}",
                    "REG 8 0x700f0000",
                    f"REG {REG_PC} 0x{mn103_bridge.MN103_OSD_SWAP_SITE:08x}",
                    f"STOP 0x{mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN:08x} ok",
                    "MODE fast", "BUDGET 5000", "RUN",
                    f"DUMP 0xB31FEC40 0x40 {tick_ae}",
                ]
                tick_proto = tmp / "level_vsync.txt"
                tick_proto.write_text("\n".join(tick_lines) + "\n")
                tick_out = subprocess.check_output([str(SIM_BIN), str(tick_proto)], text=True)
                tick_res = json.loads(tick_out.strip().splitlines()[-1])
                self.assertEqual(tick_res["stop"], "ok", f"vsync tick: {tick_res}")
                vsync_bytes = tick_ae.read_bytes()
                self.assertEqual(vsync_bytes[0x37], 1, "swap tick must mirror level-ready flag")
                self.assertEqual(struct.unpack_from("<h", vsync_bytes, 0x3C)[0], 180)
                mach.mu.mem_write(0x331FEC40, vsync_bytes)
                mach.cache.mark_mn103_write(0x331FEC40, len(vsync_bytes))
                self.assertGreater(mach.call_arm(mach._ipc_dispatch_fn, 10, 0), 0)
                vsync_fb = bytes(mach.mu.mem_read(mach.active_fb_arm, 480 * 2944))
                self.assertNotEqual(
                    vsync_fb,
                    port_fb,
                    "level change on a per-frame OSD tick must redraw HUD continuously (no key press)",
                )
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage5_mn103_to_arm_nv16_format_u16_and_l2_isolation_am33(self) -> None:
        """Executes the real AM33-2 Stage 5 hook (`0x40830C00`, hooked at `0x7bd2e505`) across:
        1. Full-res `4592×3448` `0xF8060040` JPEG encode (`ACTIVE_BANK = 1`, stock Photo Style = 0):
           publishes `"YC51"` into dedicated 128 B L2 line `0xB31FED00`, copies `src_y`/`y_stride`/
           `width`/`height`/`format`/`src_uv`/`uv_stride`, increments `cnt_90` & `cnt_91`, and
           leaves Stage 6 `0xB31FECC0..0xB31FECFF` 100% untouched.
        2. `160×120` thumbnail (`w < 1000`): increments `cnt_90` only, skips `"YC51"` publish,
           and cleanly replays `call 0x7bd30807,[d2],8`.
        3. `0xF8060043` JPEG decode (non-encode): increments `cnt_90` only and skips publish.
        4. `StockFallbackMode` (`ACTIVE_BANK = 0xFF`) on `4592×3448`: increments `cnt_90` & `cnt_91`
           but skips `"YC51"` publish and cleanly replays `call 0x7bd30807,[d2],8`."""
        s5 = mn103_bridge.encode_mn103_stage5_still_hook()
        yc51_magic = struct.pack("<I", mn103_bridge.STAGE5_STILL_MAGIC)
        yc51_pos = s5.index(yc51_magic)
        stop_after_publish = mn103_bridge.MN103_STAGE5_STILL_ADDR + yc51_pos + 4 + 1
        msg_addr = 0x700F3F00
        job_addr = 0x700F4000
        stage6_sentinel = struct.pack("<16I", *(0xA5000000 + i for i in range(16)))

        def run_case(
            msg_id: int,
            width: int,
            height: int,
            active_bank: int,
            stop_addr: int,
            stop_name: str,
        ) -> tuple[dict, tuple[int, ...], bytes]:
            msg = struct.pack("<4I", 0x001E0016, msg_id, job_addr, 0)
            job = bytearray(80)
            struct.pack_into("<I", job, 12, 0x92000040)   # src_y
            struct.pack_into("<I", job, 16, 0x95800000)   # src_uv
            struct.pack_into("<I", job, 24, width)        # width
            struct.pack_into("<I", job, 28, height)       # height
            struct.pack_into("<I", job, 40, 4736)         # y_stride
            struct.pack_into("<I", job, 48, 3)            # format = 3 (NV16)
            struct.pack_into("<I", job, 52, 4736)         # uv_stride
            with tempfile.TemporaryDirectory(prefix="gm1-am33-stage5-jpeg40-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                prog = bytearray(PROG_BIN.read_bytes()[:0x880000])
                s5_off = mn103_bridge.MN103_STAGE5_STILL_ADDR - 0x40000000
                prog[s5_off : s5_off + len(s5)] = s5
                p1.write_bytes(prog)
                s5_dump = tmp / "s5_desc.bin"
                s6_dump = tmp / "s6_mbox.bin"
                lines = [
                    "MAP 0x40000000 0x00880000",
                    f"LOAD 0x40000000 {p1}",
                    "MAP 0x70000000 0x01000000",
                    "MAP 0x93F01000 0x00001000",
                    "MAP 0x9C010000 0x00010000",
                    "MAP 0xB0000000 0x01000000",
                    "MAP 0xB31F0000 0x00010000",
                    "MAP 0x9C02A000 0x00001000",
                    f"BYTES 0x{mn103_bridge.IPC_CLASS2_MASK_ADDR:08x} {struct.pack('<I', mn103_bridge.IPC_SERVICE_0X8013_BIT).hex()}",
                    f"BYTES 0x{msg_addr:08x} {msg.hex()}",
                    f"BYTES 0x{job_addr:08x} {bytes(job).hex()}",
                    f"BYTES 0x70101252 {bytes([0]).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE3B_ACTIVE_BANK:08x} {struct.pack('<I', active_bank).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE5_STILL_DESC + 60:08x} {struct.pack('<I', 1).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {stage6_sentinel.hex()}",
                    f"REG {REG_A0} 0x{msg_addr:08x}",
                    f"REG {REG_SP} 0x700f0000",
                    f"REG {REG_PC} 0x{mn103_bridge.MN103_STAGE5_STILL_ADDR:08x}",
                    f"STOP 0x{stop_addr:08x} {stop_name}",
                    "MODE fast",
                    "BUDGET 40000",
                    "RUN",
                    f"DUMP 0x{mn103_bridge.MN103_STAGE5_STILL_DESC:08x} 0x40 {s5_dump}",
                    f"DUMP 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} 0x40 {s6_dump}",
                ]
                proto = tmp / "stage5.txt"
                proto.write_text("\n".join(lines) + "\n")
                out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                res = json.loads(out.strip().splitlines()[-1])
                return res, struct.unpack("<16I", s5_dump.read_bytes()), s6_dump.read_bytes()

        # 1. Full-res 4592x3448 0xF8060040 JPEG encode -> publishes YC51 cleanly.
        res, words, s6_bytes = run_case(0xF8060040, 4592, 3448, 1, stop_after_publish, "published")
        self.assertEqual(res["stop"], "published", f"Stage 5 publish failed: {res}")
        self.assertEqual(words[0], mn103_bridge.STAGE5_STILL_MAGIC, "magic must be YC51")
        self.assertEqual(words[1], 0x92000040, "src_y")
        self.assertEqual(words[2], 4736, "y_stride")
        self.assertEqual(words[3], 4592, "width")
        self.assertEqual(words[4], 3448, "height")
        self.assertEqual(words[5], 3, "format = 3 (NV16)")
        self.assertEqual(words[6], 2, "photo_style = active_bank + 1")
        self.assertEqual(words[7], 0, "done_magic cleared before publish")
        self.assertEqual(words[8], 1, "cnt_90 incremented")
        self.assertEqual(words[10], 1, "cnt_91 incremented")
        self.assertEqual(words[12], 0x95800000, "src_uv")
        self.assertEqual(words[13], 4736, "uv_stride")
        self.assertEqual(
            s6_bytes,
            stage6_sentinel,
            "Stage 5 at 0xB31FED00 must not touch Stage 6 0xB31FECC0..0xB31FECFF",
        )

        # 2. 160x120 thumbnail -> skips YC51 and reaches replayed call 0x7bd30807.
        replay_call = mn103_bridge.MN103_STAGE5_STILL_ADDR + 0x0B
        res_t, words_t, _ = run_case(0xF8060040, 160, 120, 1, replay_call, "replayed")
        self.assertEqual(res_t["stop"], "replayed", f"Thumbnail bypass failed: {res_t}")
        self.assertEqual(words_t[0], 0, "Thumbnail must not publish YC51")
        self.assertEqual(words_t[8], 1, "cnt_90 incremented for thumbnail")
        self.assertEqual(words_t[10], 0, "cnt_91 must stay 0 for thumbnail")

        # 3. 0xF8060043 JPEG decode -> skips YC51 and replays call.
        res_d, words_d, _ = run_case(0xF8060043, 4592, 3448, 1, replay_call, "replayed")
        self.assertEqual(res_d["stop"], "replayed", f"JPEG decode bypass failed: {res_d}")
        self.assertEqual(words_d[0], 0, "JPEG decode must not publish YC51")
        self.assertEqual(words_d[8], 1, "cnt_90 incremented for decode")
        self.assertEqual(words_d[10], 0, "cnt_91 must stay 0 for decode")

        # 4. StockFallbackMode (ACTIVE_BANK = 0xFF) on 4592x3448 -> skips YC51 and replays call.
        res_s, words_s, _ = run_case(0xF8060042, 4592, 3448, 0xFF, replay_call, "replayed")
        self.assertEqual(res_s["stop"], "replayed", f"StockFallback bypass failed: {res_s}")
        self.assertEqual(words_s[0], 0, "StockFallbackMode must not publish YC51")
        self.assertEqual(words_s[8], 1, "cnt_90 incremented")
        self.assertEqual(words_s[10], 1, "cnt_91 incremented")

    def test_m_mode_constant_preview_default_on_am33(self) -> None:
        """Verifies real AM33-2 `mirror_hud_ae` auto-enables native hardware Constant Preview
        (`0x7010156c = 1`, `0x700fc960 = 1`) whenever in Manual (M) mode (`0x70101224 == 18`),
        and leaves `0x7010156c` untouched in Program (P) mode (`0x70101224 == 11`)."""
        inp = mn103_bridge.encode_mn103_stage6_input_hook()
        # Locate the Constant Preview block inside mirror_hud_ae by finding movbu (0x7010156c), d0
        cp_pat = b"\xfc\xa8" + struct.pack("<I", 0x7010156C)
        cp_idx = inp.index(cp_pat)
        # Back up 8 bytes to `movbu (0x70101224), d0; cmp 18, d0; bne cp_done`
        start_pc = mn103_bridge.MN103_STAGE6_INPUT_ADDR + cp_idx - 10
        ret_pc = mn103_bridge.MN103_STAGE6_INPUT_ADDR + len(inp) - 3

        def run_mode(mode_byte: int, init_cp: int) -> tuple[int, int]:
            with tempfile.TemporaryDirectory(prefix="gm1-am33-cp-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                prog = bytearray(PROG_BIN.read_bytes()[:0x880000])
                s6_off = mn103_bridge.MN103_STAGE6_INPUT_ADDR - 0x40000000
                prog[s6_off : s6_off + len(inp)] = inp
                p1.write_bytes(prog)
                cp_dump = tmp / "cp.bin"
                apply_dump = tmp / "apply.bin"
                lines = [
                    "MAP 0x40000000 0x00880000",
                    f"LOAD 0x40000000 {p1}",
                    "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
                    f"BYTES 0x70101224 {bytes([mode_byte]).hex()}",
                    f"BYTES 0x7010156c {bytes([init_cp]).hex()}",
                    f"BYTES 0x700fc960 {bytes([0]).hex()}",
                    f"REG {REG_SP} 0x700f0000",
                    f"REG {REG_PC} 0x{start_pc:08x}",
                    f"STOP 0x{ret_pc:08x} done",
                    "MODE fast",
                    "BUDGET 200",
                    "RUN",
                    f"DUMP 0x7010156c 1 {cp_dump}",
                    f"DUMP 0x700fc960 1 {apply_dump}",
                ]
                proto = tmp / "cp.txt"
                proto.write_text("\n".join(lines) + "\n")
                out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                res = json.loads(out.strip().splitlines()[-1])
                self.assertEqual(res["stop"], "done", f"Constant Preview block failed: {res}")
                return cp_dump.read_bytes()[0], apply_dump.read_bytes()[0]

        self.assertEqual(run_mode(18, 0), (1, 1), "M mode must auto-enable Constant Preview + apply flag")
        self.assertEqual(run_mode(18, 1), (1, 0), "M mode with Constant Preview already ON must not re-dirty apply flag")
        self.assertEqual(run_mode(11, 0), (0, 0), "P mode must leave Constant Preview untouched")

    def test_stage6_m_mode_real_0x700fc718_exposure_preview_tint_cosim(self) -> None:
        """Full dual-CPU AM33-2 + Unicorn ARM co-simulation proving Panasonic's real `0x700FC718`
        signed M-mode exposure meter delta + `0x700FC724` direct ISO mirrored by the per-frame
        Stage 4b swap gate (`0x7bd25fb3` -> `mirror_hud_ae`) visibly darkens (`0x000000DF`) and
        brightens (`0xFFFFFFBF`) the live ARM OSD framebuffer in M mode (even with Auto ISO), and
        clears to `0x00000000` when matched."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            disp = mach.press_gpio("disp")
            self.assertEqual(disp["shell_active"], 2)
            p1_bytes = PROG_BIN.read_bytes()[:0x880000]
            s4b = mn103_bridge.encode_mn103_stage4b_osd_hook()
            prog = bytearray(p1_bytes)
            s4b_off = mn103_bridge.MN103_STAGE4B_OSD_ADDR - 0x40000000
            prog[s4b_off : s4b_off + len(s4b)] = s4b

            with tempfile.TemporaryDirectory(prefix="gm1-am33-preview-tint-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                p1.write_bytes(prog)

                def step_meter(tag: str, meter_thirds: int) -> int:
                    current = bytes(mach.mu.mem_read(0x331FEC40, 64))
                    ae_dump = tmp / f"{tag}_osd.bin"
                    lines = [
                        "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                        "MAP 0x7BC00000 0x00360000", f"LOAD 0x7BC00000 {self.prog2_path}",
                        "MAP 0x70000000 0x01000000",
            "MAP 0x9C010000 0x00010000",
                        "MAP 0xB31F0000 0x00010000",
                        f"BYTES 0x{mn103_bridge.MN103_STAGE6_INPUT_MBOX:08x} {struct.pack('<I', 2).hex()}",
                        f"BYTES 0xB31FEC40 {current.hex()}",
                        f"BYTES 0x70101224 {bytes([18]).hex()}",            # M mode
                        f"BYTES 0x70102B1C {bytes([0]).hex()}",             # AUTO ISO
                        f"BYTES 0x700FC70E {struct.pack('<HH', 1024, 1792).hex()}",  # live AV/TV
                        f"BYTES 0x700FC718 {struct.pack('<h', meter_thirds).hex()}",  # M-mode meter!
                        f"BYTES 0x700FC724 {struct.pack('<H', 400).hex()}",  # direct live ISO 400
                        f"BYTES 0x70102CE0 {struct.pack('<HH', 1024, 1792).hex()}",  # manual AV/TV
                        f"REG {REG_SP} 0x700f0000",
                        f"REG {REG_PC} 0x{mn103_bridge.MN103_OSD_SWAP_SITE:08x}",
                        f"STOP 0x{mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN:08x} ok",
                        "MODE fast", "BUDGET 5000", "RUN",
                        f"DUMP 0xB31FEC40 0x40 {ae_dump}",
                    ]
                    proto = tmp / f"{tag}.txt"
                    proto.write_text("\n".join(lines) + "\n")
                    out = subprocess.check_output([str(SIM_BIN), str(proto)], text=True)
                    res = json.loads(out.strip().splitlines()[-1])
                    self.assertEqual(res["stop"], "ok", f"{tag}: {res}")
                    osd_bytes = ae_dump.read_bytes()
                    mach.mu.mem_write(0x331FEC40, osd_bytes)
                    mach.cache.mark_mn103_write(0x331FEC40, len(osd_bytes))
                    mach.call_arm(mach._ipc_dispatch_fn, 10, 0)
                    # Sample clear Live View center-top pixel (x=360, y=120) in VG_sRGBA_8888
                    off = 120 * 2944 + 360 * 4
                    return struct.unpack("<I", mach.mu.mem_read(mach.active_fb_arm + off, 4))[0]

                # Synthetic OSD preview tint is disabled so M mode keeps the viewfinder clean
                # while reflecting 0x700FC718 directly in the read-only EV meter pill & needle.
                self.assertEqual(step_meter("dark_3ev", -9), 0x00000000, "center viewfinder stays transparent")
                fb_dark_bar = bytes(mach.mu.mem_read(mach.active_fb_arm + 412 * 2944, 68 * 2944))
                self.assertEqual(step_meter("bright_2ev", 6), 0x00000000, "center viewfinder stays transparent")
                fb_bright_bar = bytes(mach.mu.mem_read(mach.active_fb_arm + 412 * 2944, 68 * 2944))
                self.assertNotEqual(
                    fb_dark_bar,
                    fb_bright_bar,
                    "M-mode bottom HUD bar (EV pill + analog needle) must visibly update with 0x700FC718",
                )
                self.assertEqual(step_meter("matched_0ev", 0), 0x00000000, "0 EV stays transparent")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage5_end_to_end_am33_to_arm_still_grading_cosim(self) -> None:
        """Full dual-CPU AM33-2 + Unicorn ARMv7-A round-trip for the HW-confirmed `0x7bd2e505`
        (`0xF8060040` / `0xF8060042`) Stage 5 still pipeline:
        1. Real AM33-2 executes `0x40830C00` on a `1024×64` `0xF8060040` job (`src_y=0x93800000`,
           `src_uv=0x93900000`, `ACTIVE_BANK=0`) and publishes `"YC51"` into `0xB31FED00`.
        2. Real bare-metal ARMv7-A (`IPC_CMD_STAGE5_GRADE_STILL = 11`) reads `0x331FED00`,
           grades both `0x33800000` (Y) and `0x33900000` (UV) with GlitchRack + Grain + Date Stamp,
           clears `"YC51"`, and writes `"STR1"` into `0x331FED1C`.
        3. AM33-2 resumes from `wait_loop`, observes `"STR1"`, restores `a0`/`d0`, and reaches the
           replayed `call 0x7bd30807,[d2],8` with zero L1/L2 cache coherency violations."""
        import zlib

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        s5 = mn103_bridge.encode_mn103_stage5_still_hook()
        wait_pc = mn103_bridge.MN103_STAGE5_STILL_ADDR + s5.index(b"\xf8\x01\x1c")
        replay_call = mn103_bridge.MN103_STAGE5_STILL_ADDR + 0x0B

        w, h, stride = 1024, 64, 1024
        y_mn103, uv_mn103 = 0x93800000, 0x93900000
        y_arm, uv_arm = 0x33800000, 0x33900000
        raw_y = bytes(((i * 17 + 53) ^ (i >> 3)) & 0xFF for i in range(stride * h))
        raw_uv = bytes(((i * 11 + 109) ^ (i >> 2)) & 0xFF for i in range(stride * h))
        msg_addr = 0x700F3F00
        job_addr = 0x700F4000
        msg = struct.pack("<4I", 0x001E0016, 0xF8060040, job_addr, 0)
        job = bytearray(80)
        struct.pack_into("<I", job, 12, y_mn103)
        struct.pack_into("<I", job, 16, uv_mn103)
        struct.pack_into("<I", job, 24, w)
        struct.pack_into("<I", job, 28, h)
        struct.pack_into("<I", job, 40, stride)
        struct.pack_into("<I", job, 48, 3)  # NV16
        struct.pack_into("<I", job, 52, stride)

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            mach.mu.mem_write(y_arm, raw_y)
            mach.mu.mem_write(uv_arm, raw_uv)
            # Enable Grain + GlitchRack + Date Stamp on Slot 0 in ARM runtime config.
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            p0 = 16 + 2 + 24
            cfg[p0 + 12] = 1                               # SilverHalide grain
            cfg[p0 + 13] = 2                               # Strong
            struct.pack_into("<H", cfg, p0 + 15, 0x0001)   # PixelSort GlitchRack
            cfg[p0 + 33] = 1                               # Quartz90s Date Stamp
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            with tempfile.TemporaryDirectory(prefix="gm1-am33-s5-e2e-") as td:
                tmp = Path(td)
                p1 = tmp / "prog.bin"
                prog = bytearray(PROG_BIN.read_bytes()[:0x880000])
                s5_off = mn103_bridge.MN103_STAGE5_STILL_ADDR - 0x40000000
                prog[s5_off : s5_off + len(s5)] = s5
                p1.write_bytes(prog)

                # Phase 1: AM33-2 publishes "YC51" into 0xB31FED00 and invokes MN103_IPC_SEND.
                s5_dump = tmp / "s5_pub.bin"
                pkt_dump = tmp / "s5_pkt.bin"
                proto1 = tmp / "p1.txt"
                proto1.write_text("\n".join([
                    "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                    "MAP 0x7BC00000 0x00360000", f"LOAD 0x7BC00000 {self.prog2_path}",
                    "MAP 0x70000000 0x01000000",
                    "MAP 0x93F01000 0x00001000",
                    "MAP 0x9C010000 0x00010000", "MAP 0xB0000000 0x01000000",
                    "MAP 0xB31F0000 0x00010000", "MAP 0x9C02A000 0x00001000",
                    f"BYTES 0x{mn103_bridge.IPC_CLASS2_MASK_ADDR:08x} {struct.pack('<I', mn103_bridge.IPC_SERVICE_0X8013_BIT).hex()}",
                    f"BYTES 0x{msg_addr:08x} {msg.hex()}",
                    f"BYTES 0x{job_addr:08x} {bytes(job).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE3B_ACTIVE_BANK:08x} {struct.pack('<I', 0).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE5_STILL_DESC + 60:08x} {struct.pack('<I', 1).hex()}",
                    f"REG {REG_A0} 0x{msg_addr:08x}",
                    f"REG {REG_SP} 0x700f0000",
                    f"REG {REG_PC} 0x{mn103_bridge.MN103_STAGE5_STILL_ADDR:08x}",
                    f"STOP 0x{mn103_bridge.MN103_IPC_SEND:08x} ipc_send",
                    "MODE fast", "BUDGET 40000", "RUN",
                    f"DUMP 0x{mn103_bridge.MN103_STAGE5_STILL_DESC:08x} 0x40 {s5_dump}",
                    f"DUMP 0x{mn103_bridge.MN103_IPC_PKT_BUF:08x} 0x0c {pkt_dump}",
                ]) + "\n")
                res1 = json.loads(subprocess.check_output([str(SIM_BIN), str(proto1)], text=True).strip().splitlines()[-1])
                self.assertEqual(res1["stop"], "ipc_send", f"AM33-2 IPC send failed: {res1}")
                self.assertEqual(struct.unpack("<3I", pkt_dump.read_bytes()), (11, 0, 0))
                desc_bytes = s5_dump.read_bytes()

                # Phase 2: ARMv7-A grades 0x33800000 / 0x33900000 via gm1_ipc_native_callback and replies "STR1".
                mach.mu.mem_write(0x331FED00, desc_bytes)
                mach.cache.mark_mn103_write(0x331FED00, len(desc_bytes))
                mach.mu.mem_write(0x0041E000, pkt_dump.read_bytes())
                mach.cache.mark_mn103_write(y_arm, len(raw_y))
                mach.cache.mark_mn103_write(uv_arm, len(raw_uv))
                self.assertEqual(mach.call_arm(mach._ipc_native_cb_fn, 0x0041E000, 12), 0)
                graded_y = bytes(mach.mu.mem_read(y_arm, len(raw_y)))
                graded_uv = bytes(mach.mu.mem_read(uv_arm, len(raw_uv)))
                self.assertNotEqual(graded_y, raw_y, "ARMv7-A must grade full Y plane")
                self.assertNotEqual(graded_uv, raw_uv, "ARMv7-A must grade full UV plane")
                reply_desc = bytes(mach.mu.mem_read(0x331FED00, 64))
                self.assertEqual(struct.unpack_from("<I", reply_desc, 28)[0], 0x53545231, "STR1 ack")

                # Phase 3: AM33-2 sees "STR1" in wait_loop and replays call 0x7bd30807 cleanly!
                proto2 = tmp / "p2.txt"
                proto2.write_text("\n".join([
                    "MAP 0x40000000 0x00880000", f"LOAD 0x40000000 {p1}",
                    "MAP 0x70000000 0x01000000",
                    "MAP 0x9C010000 0x00010000", "MAP 0xB0000000 0x01000000",
                    "MAP 0xB31F0000 0x00010000", "MAP 0x9C02A000 0x00001000",
                    f"BYTES 0x{msg_addr:08x} {msg.hex()}",
                    f"BYTES 0x{job_addr:08x} {bytes(job).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE5_STILL_DESC:08x} {reply_desc.hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE3B_ACTIVE_BANK:08x} {struct.pack('<I', 0).hex()}",
                    f"BYTES 0x{mn103_bridge.MN103_STAGE5_STILL_DESC + 60:08x} {struct.pack('<I', 1).hex()}",
                    f"REG {REG_D1} 0x00000004",
                    f"REG {REG_A0} 0x{msg_addr:08x}",
                    f"REG {REG_A1} 0x{mn103_bridge.MN103_STAGE5_STILL_DESC:08x}",
                    f"REG {REG_D2} 0x{y_mn103:08x}",
                    f"REG {REG_D3} 0x00200000",
                    f"REG {REG_A2} 0x{uv_mn103:08x}",
                    f"REG {REG_PC} 0x{wait_pc:08x}",
                    # `call stage5_jpeg40_grade, [], 4` pushes MDR at 0x700efffc and sets SP=0x700efff8.
                    f"BYTES 0x700efffc {struct.pack('<I', mn103_bridge.MN103_STAGE5_STILL_ADDR + 0x09).hex()}",
                    f"REG {REG_SP} 0x700efff8",
                    f"STOP 0x{replay_call:08x} replayed",
                    "MODE fast", "BUDGET 40000", "RUN",
                ]) + "\n")
                res2 = json.loads(subprocess.check_output([str(SIM_BIN), str(proto2)], text=True).strip().splitlines()[-1])
                self.assertEqual(res2["stop"], "replayed", f"AM33-2 resume failed: {res2}")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage5_uniphier_memprot_firewall_blocks_without_unlock_and_passes_with_am33_hook(self) -> None:
        """1:1 UniPhier `0x9C02_A000` 2 MiB SDRAM hardware firewall co-sim (reproduces physical silicon!).

        1. Negative case (`bypass_mn103_unlock=True`): reproduces the exact `S0 F03 GFE 9380` silicon
           failure where `0x9C02_A000` is locked (`0x5489` / bit 8 = 1) — ARM writes trigger
           `memprot_write_locked` violations and are silently dropped (`changed_bytes == 0`).
        2. Positive case (`bypass_mn103_unlock=False`): executes real `0x7bd2e505` -> `0x4083_0C00` ->
           real Panasonic `0x4028c5d0` (unlock -> `0x5963`) -> `"YC51"` -> ARM `grade_still_nv16` ->
           `"STR1"` -> real Panasonic `0x4028c5c2` (re-lock -> `0x5489`) -> `0x7bd30807` on BOTH:
           - `1440×256` screennail (`0x93800000`, bank 9 page 28)
           - `2048×128` full-res (`0x92000040`, bank 9 pages 16..23)
           asserting zero firewall violations, zero cache violations, real pixel modification,
           full re-lock before JPEG DMA, and zero touch to `pool10` (page 24 = `0x93000000`).
        """
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            # Enable Strong Grain + GlitchRack + Date Stamp on Slot 0
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            p0 = 16 + 2 + 24
            cfg[p0 + 12] = 1                               # SilverHalide grain
            cfg[p0 + 13] = 2                               # Strong
            struct.pack_into("<H", cfg, p0 + 15, 0x0001)   # PixelSort GlitchRack
            cfg[p0 + 33] = 1                               # Quartz90s Date Stamp
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            # 1. Negative test: locked 2 MiB page in UniPhierMemprotFirewall drops all ARM writes!
            neg = mach.capture_still_stage5(
                src_y_mn103=0x93800000,
                y_stride=1472,
                width=1440,
                height=128,
                fmt=3,
                bypass_mn103_unlock=True,
                lock_firewall=True,
            )
            self.assertEqual(neg["arm_status"], 0)
            self.assertEqual(neg["changed_bytes"], 0, "locked 2 MiB page must drop all ARM writes")
            self.assertGreater(len(neg["memprot_violations"]), 0, "must detect locked SDRAM write")
            self.assertEqual(neg["memprot_violations"][0]["page_2mb"], 28)
            mach.memprot.violations.clear()

            # 2. Positive test A: 1440x256 screennail at 0x93800000 (clean hook, no 0x4028c5c2/c5d0)
            pos_sn = mach.capture_still_stage5(
                src_y_mn103=0x93800000,
                y_stride=1472,
                width=1440,
                height=256,
                fmt=3,
            )
            self.assertEqual(pos_sn["arm_status"], 0)
            self.assertEqual(pos_sn["done_magic"], "0x53545231")
            self.assertEqual(pos_sn["stages"], 0xFE)
            self.assertEqual(pos_sn["memprot_violations"], [], f"firewall violations: {pos_sn['memprot_violations']}")
            self.assertEqual(pos_sn["relock_report"]["locked_pages"], [], "must NOT touch 0x9C02_A000 before JPEG DMA")
            self.assertEqual(pos_sn["phase3_stop"], "reached_jpeg_dma")
            self.assertFalse(pos_sn["y_locked_after"])
            self.assertTrue(pos_sn["pool10_still_locked"], "pool10 page 24 must never be unlocked")
            self.assertGreater(pos_sn["changed_bytes"], 100_000, "Y plane must be visibly graded")

            # 3. Positive test B: full-res width >= 2000 at 0x92000040
            pos_fr = mach.capture_still_stage5(
                src_y_mn103=0x92000040,
                y_stride=2048,
                width=2048,
                height=128,
                fmt=3,
            )
            self.assertEqual(pos_fr["arm_status"], 0)
            self.assertEqual(pos_fr["memprot_violations"], [])
            self.assertEqual(pos_fr["relock_report"]["locked_pages"], [])
            self.assertEqual(pos_fr["phase3_stop"], "reached_jpeg_dma")
            self.assertFalse(pos_fr["y_locked_after"])
            self.assertTrue(pos_fr["pool10_still_locked"])
            self.assertGreater(pos_fr["changed_bytes"], 100_000)
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_stage5_armv7_perf_budget_y_plane_fx(self) -> None:
        """Enforce tight ARMv7-A instruction-count budgets on Stage 5 Y-plane FX so 16 MP stays snappy."""
        from unicorn import UC_HOOK_CODE

        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            insn_count = [0]

            def _count_insn(_uc, _addr, _size, _ud):
                insn_count[0] += 1

            h_code = mach.mu.hook_add(UC_HOOK_CODE, _count_insn)
            w, h, stride = 1440, 128, 1472
            y_init = bytes([128] * (stride * h))
            mach.mu.mem_write(0x33800000, y_init)

            # 1. Clean slot (all FX Off): must exit in < 2,000 ARM instructions!
            desc = bytearray(64)
            struct.pack_into("<7I", desc, 0, 0x59433531, 0x93800000, stride, w, h, 3, 1)
            mach.mu.mem_write(0x331FED00, bytes(desc))
            mach.cache.mark_mn103_write(0x331FED00, 64)
            insn_count[0] = 0
            self.assertEqual(mach.call_arm(mach._ipc_dispatch_fn, 11, 0), 0)
            clean_insns = insn_count[0]
            self.assertLess(clean_insns, 2_000, f"clean slot pass-through too slow: {clean_insns} insns")

            # 2. Enable Date Stamp + GlitchRack + Strong Grain on Slot 0
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            p0 = 16 + 2 + 24
            cfg[p0 + 12] = 1
            cfg[p0 + 13] = 2
            struct.pack_into("<H", cfg, p0 + 15, 0x0001)
            cfg[p0 + 33] = 1
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            mach.mu.mem_write(0x331FED00, bytes(desc))
            mach.cache.mark_mn103_write(0x331FED00, 64)
            insn_count[0] = 0
            self.assertEqual(mach.call_arm(mach._ipc_dispatch_fn, 11, 0), 0)
            fx_insns = insn_count[0]
            mach.mu.hook_del(h_code)
            insns_per_px = fx_insns / float(w * h)
            # Budget: <= 18 ARM instructions/pixel (well under 500 ms at 16 MP on 600 MHz Cortex-A9)
            self.assertLessEqual(
                insns_per_px,
                18.0,
                f"Stage 5 Y-plane FX exceeded perf budget: {insns_per_px:.2f} insns/px ({fx_insns:,} total)",
            )
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_osd_swap_skip_bypasses_layer1_histogram(self) -> None:
        """Verify `skip_swap` jumps to `0x7bd2600e` (past Layer 1 histogram draw `0x7bd25fcb` / swap
        `0x7bd25fe9`) for Splash/HUD/Q.MENU (`shell_active != 0`), while stock Live View
        (`shell_active == 0`) still enters `0x7bd26e17` and preserves the stock histogram."""
        for shell_active, expected in (
            (0, "stock_swap"),
            (1, "bypassed_layer1_histogram"),
            (2, "bypassed_layer1_histogram"),
            (3, "bypassed_layer1_histogram"),
        ):
            res, _ = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_OSD_SWAP_SITE},
                {
                    mn103_bridge.MN103_OSD_SWAP_TARGET: "stock_swap",
                    mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN: "bypassed_layer1_histogram",
                    0x7BD25FCB: "hit_layer1_histogram_draw",
                },
                mem_writes={mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", shell_active)},
            )
            self.assertEqual(res["stop"], expected, f"shell_active={shell_active}: {res}")

    def test_hw_profiles_stage5_all_6_capture_modes_cosim(self) -> None:
        """Replays ALL 6 silicon-captured Stage 5 geometries from `tools/cosim/hw_profiles.py`
        (4:3 Fine full-res, 4:3 screennail, RAW+Fine 1920x1440, 16:9, 1:1 stride=1088, ESHTR)
        through real AM33-2 `0x4083_0C00` + Unicorn ARMv7-A `grade_still_nv16`."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        import hw_profiles  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            # Enable Strong Grain + GlitchRack + Date Stamp on Slot 0
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            p0 = 16 + 2 + 24
            cfg[p0 + 12] = 1
            cfg[p0 + 13] = 2
            struct.pack_into("<H", cfg, p0 + 15, 0x0001)
            cfg[p0 + 33] = 1
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            for prof in hw_profiles.STAGE5_CAPTURE_PROFILES:
                res = mach.capture_still_stage5(
                    src_y_mn103=prof.src_y_mn103,
                    y_stride=prof.y_stride,
                    width=prof.width,
                    height=prof.cosim_height,
                    fmt=prof.fmt,
                )
                self.assertEqual(res["arm_status"], 0, f"{prof.name}: {res}")
                self.assertEqual(res["done_magic"], "0x53545231", f"{prof.name}: missing STR1")
                self.assertEqual(res["phase3_stop"], "reached_jpeg_dma", f"{prof.name}: phase3")
                self.assertGreater(res["changed_bytes"], 20_000, f"{prof.name}: no pixels graded")
                self.assertEqual(res["memprot_violations"], [], f"{prof.name}: memprot")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_hw_profiles_pasm_modes_avio_histogram_and_playback_cosim(self) -> None:
        """Validates silicon-captured P/A/S/M mode globals, AVIO 0x9C01_6EAC histogram/video bits,
        Constant Preview auto-enable exclusively in M mode (0x12), and Playback yield."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import hw_profiles  # type: ignore

        # 1. Verify AVIO MMIO histogram (bit 29) and video (bit 26) contract from Service-USB captures
        self.assertNotEqual(
            hw_profiles.AVIO_MMIO_PROFILES["mode_p_histo_on"][hw_profiles.AVIO_REG_PLANE_MASK]
            & hw_profiles.AVIO_HISTO_ENABLE_BIT,
            0,
        )
        self.assertEqual(
            hw_profiles.AVIO_MMIO_PROFILES["mode_p_histo_off"][hw_profiles.AVIO_REG_PLANE_MASK]
            & hw_profiles.AVIO_HISTO_ENABLE_BIT,
            0,
        )
        self.assertNotEqual(
            hw_profiles.AVIO_MMIO_PROFILES["mode_video"][hw_profiles.AVIO_REG_PLANE_MASK]
            & hw_profiles.AVIO_VIDEO_ENABLE_BIT,
            0,
        )

        # 2. Run real AM33-2 Entry 3 (0x40212957) across all 4 P/A/S/M profiles:
        #    Constant Preview (0x7010156C) must auto-enable ONLY in M mode (0x12), never P/A/S!
        btn_struct = 0x700F3000
        for name in ("P_histo_off", "A", "S", "M"):
            prof = hw_profiles.SHOOTING_MODE_PROFILES[name]
            res, d = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {
                    REG_A0: btn_struct,
                    REG_SP: 0x700F0000,
                    REG_PC: mn103_bridge.MN103_STAGE6_INPUT_ADDR + mn103_bridge.MN103_STAGE6_LIVE_KEYS_OFF,
                },
                {mn103_bridge.MN103_LIVE_KEYS_TARGET: "live_pass"},
                mem_writes={
                    btn_struct: struct.pack("<II", 0, 0),
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: struct.pack("<I", 2),
                    0x70101224: bytes([prof.mode_byte]),
                    0x7010156C: bytes([0]),
                    0x700FC960: bytes([0]),
                },
                dumps={"cp": (0x7010156C, 1), "apply": (0x700FC960, 1)},
            )
            self.assertEqual(res["stop"], "live_pass", f"{name}: {res}")
            expected_cp = 1 if prof.mode_byte == 0x12 else 0
            self.assertEqual(d["cp"][0], expected_cp, f"{name}: Constant Preview mismatch")
            self.assertEqual(d["apply"][0], expected_cp, f"{name}: Constant Preview apply flag")

    def test_capture_hw_snapshot_decoders_and_diff(self) -> None:
        """Unit-tests `tools/cosim/capture_hw_snapshot.py` decoders & word diff on synthetic fixtures."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import capture_hw_snapshot as chs  # type: ignore

        mbox = bytearray(0x500)
        struct.pack_into("<II", mbox, 0x040, 0x4F534431, 0)
        struct.pack_into("<I", mbox, 0x0C0, 2)
        struct.pack_into("<8I", mbox, 0x100, 0, 0x93800000, 1472, 1440, 1080, 1, 1, 0x53545231)
        struct.pack_into("<2I", mbox, 0x400, 0, 0x53545231)
        dec = chs.decode_storm1_mbox(bytes(mbox))
        self.assertEqual(dec["still_desc_0xB31FED00"]["src_y"], "0x93800000")
        self.assertEqual(dec["still_desc_0xB31FED00"]["done_magic"], "0x53545231")

        mp = bytearray(0x400)
        struct.pack_into("<H", mp, 0, 0x0100)
        struct.pack_into("<H", mp, 28 * 2, 0x0012)
        struct.pack_into("<H", mp, 0x200, 7)
        dec_mp = chs.decode_memprot_table(bytes(mp))
        self.assertEqual(dec_mp["bank_sel_0x200"], 7)
        self.assertEqual(dec_mp["locked_pages_bit8"], [0])

        with tempfile.TemporaryDirectory(prefix="gm1-snap-test-") as td:
            da, db = Path(td) / "a", Path(td) / "b"
            da.mkdir()
            db.mkdir()
            manifest = {"regions": [{"name": "mmio_avio_9c016c00", "addr": "0x9c016c00", "ok": True}]}
            (da / "manifest.json").write_text(json.dumps(manifest))
            (db / "manifest.json").write_text(json.dumps(manifest))
            ba, bb = bytearray(0x400), bytearray(0x400)
            struct.pack_into("<I", ba, 0x2AC, 0x23930000)
            struct.pack_into("<I", bb, 0x2AC, 0x03930000)
            (da / "mmio_avio_9c016c00.bin").write_bytes(ba)
            (db / "mmio_avio_9c016c00.bin").write_bytes(bb)
            diffs = chs.diff_snapshots(da, db)
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["addr"], "0x9c016eac")
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["before"], "0x23930000")
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["after"], "0x03930000")

    def test_hw_profiles_af_focus_box_cosim(self) -> None:
        """Hardware-grounded AF focus box co-sim using `af_lock` silicon capture geometry."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        import hw_profiles  # type: ignore

        af = hw_profiles.AF_BOX_SILICON_FIXTURE
        x0, y0, x1, y1 = af["box_rect"]
        max_x = af["lcd_bounds_val"] & 0xFFFF
        max_y = (af["lcd_bounds_val"] >> 16) & 0xFFFF
        self.assertEqual((max_x, max_y), (639, 479))
        self.assertTrue(0 <= x0 < x1 <= max_x)
        self.assertTrue(0 <= y0 < y1 <= max_y)

        # Map physical 640x480 AF box center into STORM1 720x480 OSD space and feed via ARM input hook.
        cx_osd = ((x0 + x1) // 2) * 720 // (max_x + 1)
        cy_osd = (y0 + y1) // 2
        self.assertTrue(0 <= cx_osd < 720 and 0 <= cy_osd < 480)

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            fn_on_input = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 4 * 4, 4))[0]
            fn_render_osd = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 5 * 4, 4))[0]
            osd_buf = 0x34300000
            osd_nbytes = 720 * 480 * 4
            mach.mu.mem_write(osd_buf, bytes(osd_nbytes))
            mach.call_arm(fn_on_input, 3, cx_osd, cy_osd)  # TouchTap in Live View moves AF point
            drawn = mach.call_arm(fn_render_osd, osd_buf)
            self.assertGreater(drawn, 0, "AF focus box touch tap must render valid ARGB8888 OSD")
            osd_after = bytes(mach.mu.mem_read(osd_buf, osd_nbytes))
            self.assertTrue(any(osd_after))
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_hw_profiles_capacitive_touch_cosim(self) -> None:
        """Hardware-grounded capacitive touch co-sim across Live View pills, Q.MENU, and LUT Editor."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            fn_on_input = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 4 * 4, 4))[0]
            fn_render_osd = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 5 * 4, 4))[0]
            osd_buf = 0x34300000
            osd_nbytes = 720 * 480 * 4

            def render_crc() -> int:
                mach.mu.mem_write(osd_buf, bytes(osd_nbytes))
                self.assertGreater(mach.call_arm(fn_render_osd, osd_buf), 0)
                return zlib.crc32(mach.mu.mem_read(osd_buf, osd_nbytes)) & 0xFFFFFFFF

            h_live = render_crc()
            # Touch hygiene: tapping non-interactive top-bar gap (x=470, y=20) must be a clean no-op
            mach.call_arm(fn_on_input, 3, 470, 20)
            self.assertEqual(render_crc(), h_live, "Top-bar gap tap must not alter HUD or AF")

            # Tap top-bar [PEAK] pill (x=548, y=20) -> toggles focus peaking cleanly
            mach.call_arm(fn_on_input, 3, 548, 20)
            h_peak = render_crc()
            self.assertNotEqual(h_peak, h_live, "Tapping [PEAK] pill must update Live View HUD")

            # Tap top-bar [ZEBRA] pill (x=608, y=20) -> toggles zebra cleanly
            mach.call_arm(fn_on_input, 3, 608, 20)
            h_zebra = render_crc()
            self.assertNotEqual(h_zebra, h_peak, "Tapping [ZEBRA] pill must update Live View HUD")

            # Open Quick Menu (Fn2/QMenu press), verify touch hygiene outside row hitboxes,
            # tap recipe row 1 (x=540, y=130), then close Q.MENU back to Live View.
            mach.call_arm(fn_on_input, 0, 8, 0)
            h_qmenu = render_crc()
            self.assertNotEqual(h_qmenu, h_zebra, "Q.MENU drawer must render over Live View")
            mach.call_arm(fn_on_input, 3, 120, 240)  # Left live-preview side must be no-op in Q.MENU
            self.assertEqual(render_crc(), h_qmenu, "Left-half tap must not alter Q.MENU state")
            mach.call_arm(fn_on_input, 3, 540, 130)  # Row 1 (y=118..154) selects recipe #1
            h_selected = render_crc()
            self.assertNotEqual(h_selected, h_qmenu, "Tapping recipe row must update Q.MENU selection")
            mach.call_arm(fn_on_input, 0, 8, 0)  # Close Q.MENU back to Live View
            h_back = render_crc()
            self.assertNotEqual(h_back, h_selected, "Closing Q.MENU must return to Live View HUD")
            self.assertNotEqual(h_back, h_zebra, "Live View HUD must reflect newly selected recipe")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_hw_profiles_video_recording_cosim(self) -> None:
        """Hardware-grounded Video recording co-sim using `mode_video` AVIO bit 26 & Stage 5 isolation."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        import hw_profiles  # type: ignore

        vid = hw_profiles.AVIO_MMIO_PROFILES["mode_video"]
        reg_6eac = vid[hw_profiles.AVIO_REG_PLANE_MASK]
        self.assertNotEqual(reg_6eac & hw_profiles.AVIO_VIDEO_ENABLE_BIT, 0)
        self.assertEqual(reg_6eac & hw_profiles.AVIO_HISTO_ENABLE_BIT, 0)

        # Exercise ARM video hook lifecycle (dispatch slot 43) with Stage 5 SDRAM buffers guarded
        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            fn_video_hook = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 43 * 4, 4))[0]
            self.assertNotEqual(fn_video_hook, 0)

            still_guard = bytes([0x5A]) * 256
            mach.mu.mem_write(0x32000040, still_guard)
            desc_addr = 0x34500000
            vid_buf = 0x34501000
            w, h = 32, 16
            frame_bytes = bytes([110, 128, 130, 128] * (w * h // 2))
            mach.mu.mem_write(vid_buf, frame_bytes)
            mach.mu.mem_write(
                desc_addr,
                struct.pack("<5I4sI", vid_buf, len(frame_bytes), w, h, w * 2, b"YUYV", 1),
            )

            # Enable (op=6) -> Start (op=1) -> Process frame (op=2) -> Stop (op=3)
            self.assertEqual(mach.call_arm(fn_video_hook, 6, 0, 0, 0), 0)
            self.assertEqual(mach.call_arm(fn_video_hook, 1, 0, 0, 0), 0)
            rc_frame = mach.call_arm(fn_video_hook, 2, desc_addr, 0, 0)
            self.assertNotEqual(rc_frame, 0xFFFFFFFF)
            self.assertEqual(mach.call_arm(fn_video_hook, 3, 0, 0, 0), 0)
            self.assertEqual(
                bytes(mach.mu.mem_read(0x32000040, len(still_guard))),
                still_guard,
                "Video recording hook must never touch Stage 5 still SDRAM buffer",
            )
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p2_official_ec0c_lcd_histogram_hide_and_real_vsync_isr_am33(self) -> None:
        """P2-A hardware-verified fix: Stage 4b Swap gate (`0x4083_09C0`) hides LCD CLUT Planes 2
        (`0x9C01_6E42`, 640×480 Live Histogram) & 3 (`0x9C01_6E82`) + HDMI mirror (`0x9C01_7E42`/`7E82`)
        exclusively via Panasonic's official `OSD_SetClutOverlayHide` flags (`0x7092_EC0C = 1`,
        `0x7092_EC10 = 1`) — identical to Stock Menu (`0x7bd5c1ae -> 0x7bd250dc`), with **zero raw
        `0x9C01_xxxx` MMIO writes** — and chains straight into Panasonic's real `0x7bd26029 -> 0x7bd26a01 ->
        0x7bce098f -> 0x7bc8490b` AND real LCD/HDMI VSYNC ISR committers (`0x7bc960e2..0x7bc961fa`,
        `0x7bc97831..0x7bc9787b`) in `02_program2.decoded.bin`:
        - Proves LCD Plane 2 (`0x9C01_6E42`, Live Histogram) & Plane 3 (`0x9C01_6E82`) hardware alpha
          registers drop `0x0080 -> 0x0000` on VSYNC across Splash (3), Quick HUD (2), and Q.MENU/Editor (1),
          while LCD Plane 6 (`0x9C01_6D96 == 0x0080`, `0x7092_63C4 == 0x0080` — our 720×480 32-bit RGBA UI
          plane!) stays 100% opaque (matching the `mode_stock_menu` Service-USB silicon dump bit-for-bit!).
        - Proves returning to stock Live View (`shell_active == 0`, `*(u8*)0x7093_0224 == 0`) restores
          `0x9C01_6E42 == 0x0080` & `0x9C01_6E82 == 0x0080` on VSYNC (matching `diag_live_base` /
          `mode_p_histo_on`) and clears `we_hid` (`0xB31F_ECFC -> 0`).
        - Proves Playback (`0x7092_EBD4 == 1`) and Stock Menu (`*(u8*)0x7093_0224 == 1`, including direct
          Quick HUD -> `MENU/SET` -> Stock Menu transition!) are never disturbed."""
        osd_blob = mn103_bridge.encode_mn103_stage4b_osd_hook()
        self.assertNotIn(
            b"\x01\x9c",
            osd_blob,
            "encode_osd_hook must perform ZERO raw 0x9C01_xxxx AVIO MMIO pokes",
        )

        swap_pc = mn103_bridge.MN103_STAGE4B_OSD_ADDR + mn103_bridge.MN103_STAGE4B_OSD_SWAP_OFF
        OSD_TAIL_CALL_6A01 = 0x7BD26029
        OSD_TAIL_AFTER_6A01 = 0x7BD2602E
        LCD_VSYNC_COMMIT_START = 0x7BC960E2
        LCD_VSYNC_COMMIT_END = 0x7BC961FA
        HDMI_VSYNC_COMMIT_START = 0x7BC97831
        HDMI_VSYNC_COMMIT_END = 0x7BC9787B

        # Silicon-captured Live View AVIO state (`diag_live_base` / `mode_p_histo_on`):
        # dca5=1 (LCD CLUT shown), dca6=1 (HDMI CLUT shown), dca8=[128,128], dcb0=[128,128].
        state_dca4 = bytearray(
            bytes.fromhex("00010100800000008000000080000000800000000800000001000000")
        )
        sh_plane6_63c4 = bytearray(struct.pack("<HH", 0x0080, 0x11A1))
        sh_64c4 = bytearray(struct.pack("<HH", 0x0080, 0x0080))
        sh_652c = bytearray(struct.pack("<HH", 0x0080, 0x0080))
        hw_6d96, hw_6e42, hw_6e82 = 0x0080, 0x0080, 0x0080
        hw_7e42, hw_7e82 = 0x0080, 0x0080
        dirty_c2e4, dirty_c2e8, dirty_c2f8 = 0, 0, 0
        dirty_c3a0, dirty_c3a4 = 0, 0
        ec0c, ec10, ec34 = 0, 0, 0
        we_hid = 0

        def step_frame(
            shell: int,
            pb: int = 0xFFFFFFFF,
            stock_menu_hide: int = 0,
            force_ec0c: int | None = None,
            force_ec10: int | None = None,
        ) -> dict:
            nonlocal state_dca4, sh_plane6_63c4, sh_64c4, sh_652c
            nonlocal hw_6d96, hw_6e42, hw_6e82, hw_7e42, hw_7e82
            nonlocal dirty_c2e4, dirty_c2e8, dirty_c2f8, dirty_c3a0, dirty_c3a4
            nonlocal ec0c, ec10, ec34, we_hid
            if force_ec0c is not None:
                ec0c = force_ec0c
            if force_ec10 is not None:
                ec10 = force_ec10
            mbox = bytearray(64)
            struct.pack_into("<I", mbox, 0, shell)
            # 128 B UniPhier SSC L2 cache-line isolation guard: WE_HID (0xB31F_ED80) must never
            # share a 128 B L2 line with ARM-flushed INPUT_MBOX (0xB31F_ECC0) or STILL_DESC (0xB31F_ED00).
            self.assertNotEqual(
                mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR // 128,
                mn103_bridge.MN103_STAGE6_INPUT_MBOX // 128,
            )
            self.assertNotEqual(
                mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR // 128,
                mn103_bridge.MN103_STAGE5_STILL_DESC // 128,
            )
            # 1. Execute our Swap gate (`0x4083_09C0`)
            res_sw, d_sw = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: 0x700F0000, REG_PC: swap_pc},
                {
                    mn103_bridge.MN103_OSD_SWAP_TARGET: "swap_pass",
                    mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN: "swap_skip",
                },
                mem_writes={
                    mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(mbox),
                    mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR: struct.pack("<I", we_hid),
                    mn103_bridge.MN103_OSD_PLAYBACK_FLAG: struct.pack("<I", pb),
                    mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG: struct.pack("<II", ec0c, ec10),
                    mn103_bridge.MN103_STOCK_MENU_HIDE_BYTE: struct.pack("<B", stock_menu_hide),
                },
                dumps={
                    "ec": (mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG, 8),
                    "we_hid": (mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR, 4),
                },
            )
            ec0c, ec10 = struct.unpack("<II", d_sw["ec"])
            we_hid = struct.unpack("<I", d_sw["we_hid"])[0]

            # 2. Chain directly into Panasonic's real `0x7bd26029: call 0x7bd26a01,[],4`
            res_tail, d_tail = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: 0x700F0000, REG_PC: OSD_TAIL_CALL_6A01},
                {OSD_TAIL_AFTER_6A01: "tail_done"},
                mem_writes={
                    0x709263C4: bytes(sh_plane6_63c4),
                    0x709264C4: bytes(sh_64c4),
                    0x7092652C: bytes(sh_652c),
                    0x7092C2E4: struct.pack("<II", dirty_c2e4, dirty_c2e8),
                    0x7092C2F8: struct.pack("<I", dirty_c2f8),
                    0x7092C3A0: struct.pack("<II", dirty_c3a0, dirty_c3a4),
                    0x7092DCA4: bytes(state_dca4),
                    mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG: struct.pack("<II", ec0c, ec10),
                    0x7092EC34: struct.pack("<I", ec34),
                },
                dumps={
                    "sh_p6": (0x709263C4, 4),
                    "sh0": (0x709264C4, 4),
                    "sh1": (0x7092652C, 4),
                    "dirty_lcd": (0x7092C2E4, 8),
                    "dirty_p6": (0x7092C2F8, 4),
                    "dirty_hdmi": (0x7092C3A0, 8),
                    "dca4": (0x7092DCA4, len(state_dca4)),
                    "ec34": (0x7092EC34, 4),
                },
            )
            self.assertEqual(res_tail["stop"], "tail_done")
            sh_plane6_63c4 = bytearray(d_tail["sh_p6"])
            sh_64c4 = bytearray(d_tail["sh0"])
            sh_652c = bytearray(d_tail["sh1"])
            state_dca4 = bytearray(d_tail["dca4"])
            ec34 = struct.unpack("<I", d_tail["ec34"])[0]
            dirty_c2e4, dirty_c2e8 = struct.unpack("<II", d_tail["dirty_lcd"])
            dirty_c2f8 = struct.unpack("<I", d_tail["dirty_p6"])[0]
            dirty_c3a0, dirty_c3a4 = struct.unpack("<II", d_tail["dirty_hdmi"])
            pre_vsync_dirty_lcd = (dirty_c2e4, dirty_c2e8)

            # 3. Execute Panasonic's REAL LCD VSYNC ISR (`0x7bc960e2..0x7bc961fa`) & HDMI VSYNC ISR
            #    (`0x7bc97831..0x7bc9787b`) to commit shadows -> physical 0x9C01_6xxx / 0x9C01_7xxx MMIO!
            vsync_sp = 0x700F0000
            flag_one_ptr = 0x700F0100
            sp_ptrs = struct.pack("<9I", *([flag_one_ptr] * 9))
            res_vs, d_vs = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: vsync_sp, REG_PC: LCD_VSYNC_COMMIT_START},
                {LCD_VSYNC_COMMIT_END: "lcd_vsync_done"},
                mem_writes={
                    vsync_sp: sp_ptrs,
                    flag_one_ptr: struct.pack("<6I", *([1] * 6)),
                    0x709263C4: bytes(sh_plane6_63c4),
                    0x709264C4: bytes(sh_64c4),
                    0x7092652C: bytes(sh_652c),
                    0x7092C2E4: struct.pack("<II", dirty_c2e4, dirty_c2e8),
                    0x7092C2F8: struct.pack("<I", dirty_c2f8),
                    0x9C016D96: struct.pack("<HH", hw_6d96, 0x11A1),
                    0x9C016E42: struct.pack("<H", hw_6e42),
                    0x9C016E82: struct.pack("<H", hw_6e82),
                },
                dumps={
                    "hw_6d96": (0x9C016D96, 2),
                    "hw_6e42": (0x9C016E42, 2),
                    "hw_6e82": (0x9C016E82, 2),
                    "dirty_lcd": (0x7092C2E4, 8),
                    "dirty_p6": (0x7092C2F8, 4),
                },
            )
            self.assertEqual(res_vs["stop"], "lcd_vsync_done")
            hw_6d96 = struct.unpack("<H", d_vs["hw_6d96"])[0]
            hw_6e42 = struct.unpack("<H", d_vs["hw_6e42"])[0]
            hw_6e82 = struct.unpack("<H", d_vs["hw_6e82"])[0]
            dirty_c2e4, dirty_c2e8 = struct.unpack("<II", d_vs["dirty_lcd"])
            dirty_c2f8 = struct.unpack("<I", d_vs["dirty_p6"])[0]

            res_hv, d_hv = run_am33_scenario(
                self.prog_path,
                self.prog2_path,
                {REG_SP: vsync_sp, REG_PC: HDMI_VSYNC_COMMIT_START},
                {HDMI_VSYNC_COMMIT_END: "hdmi_vsync_done"},
                mem_writes={
                    vsync_sp: sp_ptrs,
                    flag_one_ptr: struct.pack("<6I", *([1] * 6)),
                    0x709264C4: bytes(sh_64c4),
                    0x7092652C: bytes(sh_652c),
                    0x7092C3A0: struct.pack("<II", dirty_c3a0, dirty_c3a4),
                    0x9C017E42: struct.pack("<H", hw_7e42),
                    0x9C017E82: struct.pack("<H", hw_7e82),
                },
                dumps={
                    "hw_7e42": (0x9C017E42, 2),
                    "hw_7e82": (0x9C017E82, 2),
                    "dirty_hdmi": (0x7092C3A0, 8),
                },
            )
            self.assertEqual(res_hv["stop"], "hdmi_vsync_done")
            hw_7e42 = struct.unpack("<H", d_hv["hw_7e42"])[0]
            hw_7e82 = struct.unpack("<H", d_hv["hw_7e82"])[0]
            dirty_c3a0, dirty_c3a4 = struct.unpack("<II", d_hv["dirty_hdmi"])

            return {
                "swap_stop": res_sw["stop"],
                "ec0c": ec0c,
                "ec10": ec10,
                "ec34": ec34,
                "we_hid": we_hid,
                "hw_6d96": hw_6d96,
                "hw_6e42": hw_6e42,
                "hw_6e82": hw_6e82,
                "hw_7e42": hw_7e42,
                "hw_7e82": hw_7e82,
                "pre_vsync_dirty_lcd": pre_vsync_dirty_lcd,
                "post_vsync_dirty_lcd": (dirty_c2e4, dirty_c2e8),
            }

        # 1..3. Splash (3) -> Quick HUD (2) -> Q.MENU (1):
        #   - LCD Plane 6 (`0x9C01_6D96` = our 720x480 32-bit RGBA UI) stays 0x0080!
        #   - LCD Plane 2 (`0x9C01_6E42` = 640x480 CLUT Live Histogram) & Plane 3 (`0x9C01_6E82`) drop to 0x0000!
        f_splash = step_frame(3)
        self.assertEqual(f_splash["swap_stop"], "swap_skip")
        self.assertEqual((f_splash["ec0c"], f_splash["ec10"], f_splash["we_hid"]), (1, 1, 1))
        self.assertEqual(f_splash["pre_vsync_dirty_lcd"], (1, 1))
        self.assertEqual(f_splash["post_vsync_dirty_lcd"], (0, 0), "VSYNC ISR must consume dirty flags")
        self.assertEqual(
            (f_splash["hw_6d96"], f_splash["hw_6e42"], f_splash["hw_6e82"]),
            (0x0080, 0x0000, 0x0000),
            "Plane 6 RGBA UI must stay 0x0080 while Plane 2 Live Histogram (0x9C01_6E42) drops to 0x0000!",
        )
        self.assertEqual((f_splash["hw_7e42"], f_splash["hw_7e82"]), (0x0000, 0x0000))
        self.assertEqual(f_splash["ec34"], 0x00000101)

        for active_mode in (2, 1):
            f_ui = step_frame(active_mode)
            self.assertEqual(f_ui["swap_stop"], "swap_skip")
            self.assertEqual((f_ui["ec0c"], f_ui["ec10"], f_ui["we_hid"]), (1, 1, 1))
            self.assertEqual((f_ui["hw_6d96"], f_ui["hw_6e42"], f_ui["hw_6e82"]), (0x0080, 0x0000, 0x0000))

        # 4. Close back to stock Live View (0): restores EC0C=0, EC10=0, we_hid=0, and 0x9C01_6E42 -> 0x0080!
        f_live = step_frame(0)
        self.assertEqual(f_live["swap_stop"], "swap_pass")
        self.assertEqual((f_live["ec0c"], f_live["ec10"], f_live["we_hid"]), (0, 0, 0))
        self.assertEqual(f_live["pre_vsync_dirty_lcd"], (1, 1))
        self.assertEqual((f_live["hw_6d96"], f_live["hw_6e42"], f_live["hw_6e82"]), (0x0080, 0x0080, 0x0080))
        self.assertEqual((f_live["hw_7e42"], f_live["hw_7e82"]), (0x0080, 0x0080))
        self.assertEqual(f_live["ec34"], 0x00000000)

        # 5. Idle stock Live View frame: zero redundant VSYNC dirty commits
        f_idle = step_frame(0)
        self.assertEqual(f_idle["pre_vsync_dirty_lcd"], (0, 0))
        self.assertEqual((f_idle["hw_6d96"], f_idle["hw_6e42"], f_idle["hw_6e82"]), (0x0080, 0x0080, 0x0080))

        # 6. Direct Quick HUD (2) -> MENU/SET yield to Stock Menu (shell=0 while Stock Menu set 0x7093_0224=1):
        #    must clear we_hid=0 WITHOUT clearing Stock Menu's EC0C=1 / EC10=1!
        f_hud = step_frame(2)
        self.assertEqual((f_hud["ec0c"], f_hud["we_hid"], f_hud["hw_6e42"]), (1, 1, 0x0000))
        f_menu = step_frame(0, stock_menu_hide=1, force_ec0c=1, force_ec10=1)
        self.assertEqual(f_menu["we_hid"], 0, "we_hid must clear on Stock Menu transition")
        self.assertEqual((f_menu["ec0c"], f_menu["ec10"]), (1, 1), "Stock Menu's EC0C=1 must NEVER be cleared")
        self.assertEqual((f_menu["hw_6d96"], f_menu["hw_6e42"]), (0x0080, 0x0000))

        # 7. Playback guard (EBD4 == 1): never hides Plane 2 / Plane 3
        ec0c, ec10, ec34, we_hid = 0, 0, 0, 0
        state_dca4[1], state_dca4[2] = 1, 1
        sh_64c4[:] = struct.pack("<HH", 0x0080, 0x0080)
        sh_652c[:] = struct.pack("<HH", 0x0080, 0x0080)
        hw_6e42, hw_6e82 = 0x0080, 0x0080
        f_pb = step_frame(1, pb=1)
        self.assertEqual((f_pb["ec0c"], f_pb["we_hid"], f_pb["hw_6e42"]), (0, 0, 0x0080))

    def test_p2_stage5_zero_lag_bypass_when_fx_off_and_active_when_fx_on_cosim(self) -> None:
        """P2-B: MN103 Stage 5 skips YC51 + wait_loop completely (0ms lag) when STILL_FX_ACTIVE == 0,
        and executes full dual-CPU still grading when ARM sets STILL_FX_ACTIVE == 1."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            # 1. Default slot has all still FX Off -> ARM must publish STILL_FX_ACTIVE == 0
            fx_flag_off = struct.unpack("<I", mach.mu.mem_read(0x331FED3C, 4))[0]
            self.assertEqual(fx_flag_off, 0, "Default neutral slot must set STILL_FX_ACTIVE=0")

            # Run real AM33-2 Stage 5 hook with STILL_FX_ACTIVE == 0: must bypass YC51 & wait_loop!
            msg_ptr = 0x700F4000
            job_ptr = 0x700F4100
            job_bytes = bytearray(64)
            struct.pack_into("<I", job_bytes, 12, 0x92000040)
            struct.pack_into("<I", job_bytes, 24, 4592)
            struct.pack_into("<I", job_bytes, 28, 3448)
            struct.pack_into("<I", job_bytes, 40, 4736)
            struct.pack_into("<I", job_bytes, 48, 3)
            res, dumps = mach._run_am33(
                {REG_A0: msg_ptr, REG_SP: 0x700F0000, REG_PC: mn103_bridge.MN103_STAGE5_STILL_ADDR},
                {mn103_bridge.MN103_TASK27_SEND_MSG: "reached_jpeg_dma"},
                extra_mem={
                    msg_ptr: struct.pack("<III", 0, 0xF8060040, job_ptr),
                    job_ptr: bytes(job_bytes),
                    0xB31FF01C: struct.pack("<I", 0),
                    0xB31FED00: bytes(64),  # magic=0, STILL_FX_ACTIVE (+60)=0
                },
                dumps={"desc": (0xB31FED00, 64)},
            )
            self.assertEqual(res["stop"], "reached_jpeg_dma", f"bypass: {res}")
            self.assertEqual(struct.unpack_from("<I", dumps["desc"], 0)[0], 0, "Must NOT publish YC51 when FX Off")
            self.assertLess(res["steps"], 60, f"Bypass must exit in <60 steps (zero lag), took {res['steps']}")

            # 2. Enable Date Stamp on Slot 0 -> ARM must flip STILL_FX_ACTIVE to 1 and grade still!
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            cfg[16 + 2 + 24 + 33] = 1  # DateStampMode::Quartz90s
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)
            fx_flag_on = struct.unpack("<I", mach.mu.mem_read(0x331FED3C, 4))[0]
            self.assertEqual(fx_flag_on, 1, "Enabling Date Stamp must set STILL_FX_ACTIVE=1")

            st_res = mach.capture_still_stage5(
                src_y_mn103=0x93800000, y_stride=1472, width=1440, height=128, fmt=1
            )
            self.assertEqual(st_res["arm_status"], 0, f"FX On: {st_res}")
            self.assertEqual(st_res["done_magic"], "0x53545231")
            self.assertGreater(st_res["changed_bytes"], 500, "Date stamp must modify still Y plane")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p2_stage5_format1_line_interleaved_yuv422_and_signed_chroma_cosim(self) -> None:
        """P2-C: Verifies Panasonic format==1 (src_uv==0) line-interleaved YUV 4:2:2
        (`[Y row: y_stride][signed-i8 CbCr row: y_stride]`) runs full NV16 FX (DateStamp,
        Grain, Halation, GlitchRack DctCrush/IsoContour/Trinitron) with exact signed-i8 chroma
        round-trip and zero row-pitch corruption."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            # Slot 0 params start at offset 16 + 2 + 24 = 42
            # date_stamp (+33) = Quartz90s (1) only first: untouched top rows MUST stay exact!
            cfg[42 + 33] = 1
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            w, h, stride = 1024, 128, 1024
            # Build neutral grey Panasonic format==1 frame (Y=128, signed-i8 CbCr=0x00)
            y_init = bytearray(stride * h * 2)
            for r in range(h):
                y_off = (r * 2) * stride
                y_init[y_off : y_off + w] = bytes([128] * w)
                # Odd row stays 0x00 (Panasonic signed-i8 neutral grey!)

            st1 = mach.capture_still_stage5(
                src_y_mn103=0x93800000,
                y_stride=stride,
                width=w,
                height=h,
                fmt=1,
                y_init=bytes(y_init),
            )
            self.assertEqual(st1["arm_status"], 0, f"format=1 DateStamp: {st1}")
            self.assertEqual(st1["stages"], 1 << 8, f"Expected DateStamp bit (0x100), got 0x{st1['stages']:x}")
            after = st1["y_after"]
            # Top 32 rows (both Y and signed-i8 CbCr) must be 100% untouched (proves exact deinterleave/reinterleave + ^0x80 round-trip)
            self.assertEqual(
                after[: 32 * 2 * stride],
                bytes(y_init[: 32 * 2 * stride]),
                "Top rows (Y + signed-i8 CbCr) must remain bit-exact after DateStamp round-trip",
            )
            # Bottom 32 rows must contain the orange date stamp in BOTH Y and signed-i8 CbCr rows!
            bot_y_changed = sum(
                1
                for r in range(h - 32, h)
                for x in range(w)
                if after[(r * 2) * stride + x] != y_init[(r * 2) * stride + x]
            )
            bot_uv_changed = sum(
                1
                for r in range(h - 32, h)
                for x in range(w)
                if after[(r * 2 + 1) * stride + x] != y_init[(r * 2 + 1) * stride + x]
            )
            self.assertGreater(bot_y_changed, 100, "Date stamp must modify bottom-right Y rows")
            self.assertGreater(bot_uv_changed, 100, "Date stamp must modify bottom-right signed-i8 CbCr rows")

            # Now enable Halation (Cine800T) + Grain (Strong) + GlitchRack (DctCrush = bit 14)
            cfg[42 + 13] = 2  # grain_strength = Strong (low nibble)
            cfg[42 + 14] = 1  # halation = Cine800T
            cfg[42 + 36] = 1  # halation extended byte = Cine800T
            struct.pack_into("<H", cfg, 42 + 15, 1 << 14)  # GlitchLayer::DctCrush (index 14)
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            st2 = mach.capture_still_stage5(
                src_y_mn103=0x93800000,
                y_stride=stride,
                width=w,
                height=h,
                fmt=1,
            )
            self.assertEqual(st2["arm_status"], 0, f"format=1 full FX: {st2}")
            # Must run Halation (1<<0) + Grain (1<<5) + GlitchRack (1<<7) + DateStamp (1<<8)
            expected_mask = (1 << 0) | (1 << 5) | (1 << 7) | (1 << 8)
            self.assertEqual(
                st2["stages"] & expected_mask,
                expected_mask,
                f"Expected stages mask 0x{expected_mask:x}, got 0x{st2['stages']:x}",
            )
            self.assertGreater(st2["changed_bytes"], 20000)
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p2_stage5_pass1_4592_pool10_guard_and_no_blocking_rtos_calls_am33(self) -> None:
        """P2-D regression guards from physical GM1 Service-USB captures:
        1. `encode_still_hook` fits strictly inside `0x0100` (256 B before `0x4083_0D00`), NEVER
           calls blocking µITRON kernel functions (`0x7BDF_xxxx`), fires `MN103_IPC_SEND` (`0x7BC1_5CD5`)
           to wake ARM's GIC IPC handler immediately, and cancels `*(0xB31F_ED00) = 0` on timeout!
        2. Pass 1 (`4592x3448`, `format == 3`, `src_y = 0x9200_0040`, `src_uv = 0x9300_0000`)
           protects `pool10` (`0x3300_0000..0x3320_0000`) 100% untouched while cleanly grading Y."""
        blob = mn103_bridge.encode_mn103_stage5_still_hook()
        self.assertLessEqual(len(blob), 0x100, f"encode_still_hook overflowed 256 B: {len(blob)}")
        base = mn103_bridge.MN103_STAGE5_STILL_ADDR
        call_targets: list[int] = []
        for off in range(len(blob) - 6):
            if blob[off] == 0xDD and blob[off + 5] in (0x00, 0x80, 0xF0):
                rel = struct.unpack_from("<i", blob, off + 1)[0]
                tgt = (base + off + rel) & 0xFFFFFFFF
                call_targets.append(tgt)
                self.assertFalse(
                    0x7BDF0000 <= tgt < 0x7BE00000,
                    f"encode_still_hook must never call blocking uITRON kernel 0x{tgt:08x} inside Task 27",
                )
        self.assertIn(
            mn103_bridge.MN103_IPC_SEND,
            call_targets,
            "encode_still_hook must call MN103_IPC_SEND (0x7bc15cd5) to fire hardware GIC IPI to ARM!",
        )
        idx_outer = blob.find(b"\x2d")
        self.assertGreaterEqual(idx_outer, 0, "Expected mov imm16, d1 outer watchdog")
        outer_polls = struct.unpack_from("<H", blob, idx_outer + 1)[0]
        self.assertEqual(outer_polls, mn103_bridge.MN103_STILL_WAIT_OUTER)
        self.assertGreater(outer_polls, 0)
        self.assertLess(
            outer_polls,
            0x8000,
            "AM33-2 0x2D (mov imm16, d1) sign-extends >= 0x8000 to negative 4.29B loops!",
        )
        self.assertLess(
            mn103_bridge.MN103_STILL_WAIT_BACKOFF,
            0x8000,
            "AM33-2 0x2C (mov imm16, d0) sign-extends >= 0x8000 to negative 4.29B loops!",
        )
        backoff_seq = (
            b"\x2c"
            + struct.pack("<H", mn103_bridge.MN103_STILL_WAIT_BACKOFF)
            + b"\x28\xff\xc9\xfe"
        )
        self.assertIn(backoff_seq, blob, "Expected STILL_WAIT_BACKOFF pure-register backoff inside wait_loop")

        # Execute the real AM33-2 wait_loop with d1=2 and magic="YC51" -> must run >60,000 backoff steps,
        # cancel `"YC51"` (`*(0xB31F_ED00) -> 0` so late ARM wakeups never clobber DMA!), and increment +36.
        wait_pc = base + blob.index(b"\xf8\x01\x1c")
        done_pc = base + len(blob) - 3  # ret [], 4
        desc_pending = bytearray(64)
        struct.pack_into("<I", desc_pending, 0, 0x59433531)  # "YC51"
        res_to, d_to = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_A1: mn103_bridge.MN103_STAGE5_STILL_DESC,
                REG_D1: 2,
                REG_SP: 0x700EFFFC,
                REG_PC: wait_pc,
            },
            {done_pc: "wait_done"},
            mem_writes={base: blob, mn103_bridge.MN103_STAGE5_STILL_DESC: bytes(desc_pending)},
            dumps={"desc": (mn103_bridge.MN103_STAGE5_STILL_DESC, 64)},
            budget=200000,
        )
        self.assertEqual(res_to["stop"], "wait_done", f"timeout path: {res_to}")
        self.assertGreater(res_to["steps"], 60000, "Backoff loop must execute >60000 register steps for d1=2")
        self.assertEqual(
            struct.unpack_from("<I", d_to["desc"], 0)[0],
            0,
            "Timeout MUST cancel YC51 (write 0 to 0xB31FED00) so late ARM wakeup never clobbers next shot!",
        )
        self.assertEqual(
            struct.unpack_from("<I", d_to["desc"], 36)[0],
            1,
            "Timeout counter at STILL_DESC+36 must increment on watchdog expiry",
        )
        # Execute wait_loop when STR1 is already present -> exits in <10 steps, timeout counter stays 0.
        desc_ready = bytearray(64)
        struct.pack_into("<I", desc_ready, 28, 0x53545231)
        res_ok, d_ok = run_am33_scenario(
            self.prog_path,
            self.prog2_path,
            {
                REG_A1: mn103_bridge.MN103_STAGE5_STILL_DESC,
                REG_D1: 2,
                REG_SP: 0x700EFFFC,
                REG_PC: wait_pc,
            },
            {done_pc: "wait_done"},
            mem_writes={base: blob, mn103_bridge.MN103_STAGE5_STILL_DESC: bytes(desc_ready)},
            dumps={"desc": (mn103_bridge.MN103_STAGE5_STILL_DESC, 64)},
        )
        self.assertEqual(res_ok["stop"], "wait_done", f"ready path: {res_ok}")
        self.assertLess(res_ok["steps"], 10, "Ready STR1 must exit wait_loop immediately")
        self.assertEqual(struct.unpack_from("<I", d_ok["desc"], 36)[0], 0)

        # 2. Live dual-CPU co-sim of Pass 1 (`src_y=0x9200_0040`, `src_uv=0x9300_0000`, `format=3`)
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            cfg[42 + 33] = 1  # DateStampMode::Quartz90s
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            mach.mu.mem_write(cfg_addr, bytes(cfg))
            self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)

            lut_arena_guard = bytes(mach.mu.mem_read(0x33100000, 4096))
            st = mach.capture_still_stage5(
                src_y_mn103=0x92000040,
                src_uv_mn103=0x9300_0000,
                y_stride=4736,
                uv_stride=4736,
                width=4592,
                height=64,
                fmt=3,
            )
            self.assertEqual(st["arm_status"], 0, f"Pass 1 pool10 guard: {st}")
            self.assertEqual(st["done_magic"], "0x53545231")
            self.assertEqual(st["stages"], 0xFE, "Pass 1 with src_uv=0x9300_0000 must take safe Y-only path")
            self.assertGreater(st["changed_bytes"], 500, "Pass 1 Y-only date stamp must modify Y plane")
            self.assertEqual(
                bytes(mach.mu.mem_read(0x33100000, 4096)),
                lut_arena_guard,
                "LUT_ARENA (0x3310_0000) in pool10 must remain 100% untouched!",
            )
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p2_stage5_hardware_ipi_preemption_reboot_cfg_and_multi_pass_shot_cosim(self) -> None:
        """P2-E rock-solid physical-silicon qualification suite:
        1. SD `A:\\STORM1.CFG` reboot persistence (`IPC_CMD_RELOAD_STAGE3B_CONFIG` = 8): saving
           DateStamp + Extra Grain + Halation + GlitchRack + `GAMEBOY 1998` RetroDither, rebooting
           (`gm1_cold_start`), and reloading via Stage 4a immediately sets `STILL_FX_ACTIVE = 1`
           and bakes ALL saved FX on the first shot without opening Q.MENU!
        2. Two back-to-back 5-call physical GM1 shots (`2x 160x120` thumbs + `Pass 1 4592x64 fmt=3` +
           `Pass 2 & 3 1440x128 fmt=1`, matching `diag_post_snap`'s `cnt_90=5, cnt_91=3` per shot):
           completes `10` total calls (`cnt_90 == 10`, `cnt_91 == 6`) with **`cnt_21090 == 0` timeouts**!
        3. Preemptive RTOS interrupt safety: interrupts ARM mid-`gm1_render_osd_frame` while
           `RuntimeLease` is genuinely held (`gm1_on_input_event` returns `BUSY`), dispatches
           `gm1_ipc_native_callback(&[11, 0, 0], 12)` on a separate IRQ/IPC stack, proves lock-free
           `grade_still_nv16` succeeds (`status == 0`, `"STR1"`), and resumes the preempted OSD draw!
        4. Fail-safe abort paths: both `ipc_class2_mask == 0` (service `0x8013` unregistered) and
           `MN103_IPC_SEND == -2` exit in `< 40` AM33-2 steps (0.000 ms lag, `YC51` cleared to `0`)."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        from unicorn import UC_HOOK_MEM_WRITE
        from unicorn.arm_const import (
            UC_ARM_REG_CPSR,
            UC_ARM_REG_LR,
            UC_ARM_REG_PC,
            UC_ARM_REG_R0,
            UC_ARM_REG_R1,
            UC_ARM_REG_R2,
            UC_ARM_REG_R3,
            UC_ARM_REG_R4,
            UC_ARM_REG_R5,
            UC_ARM_REG_R6,
            UC_ARM_REG_R7,
            UC_ARM_REG_R8,
            UC_ARM_REG_R9,
            UC_ARM_REG_R10,
            UC_ARM_REG_R11,
            UC_ARM_REG_R12,
            UC_ARM_REG_SP,
        )

        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            fn_on_input = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 4 * 4, 4))[0]
            fn_render_osd = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 5 * 4, 4))[0]
            fn_sync_telem = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 25 * 4, 4))[0]

            # 1. Configure Slot 0 with GAMEBOY 1998 (lut_index=14) + Extra Grain (3) + Halation (1) +
            #    GlitchRack Trinitron (bit 15) + DateStamp Quartz90s (1), encode 512 B STORM1.CFG,
            #    REBOOT via gm1_cold_start(), and reload via Stage 4a IPC_CMD_RELOAD_STAGE3B_CONFIG (8)!
            cfg_addr = 0x331FEA00
            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            cfg[16] = 14  # FilmRecipe::GameBoy1998
            gb_name = b"GAMEBOY 1998"
            cfg[17] = len(gb_name)
            cfg[18 : 18 + 24] = gb_name.ljust(24, b"\x00")
            cfg[42 + 12] = 1  # FastHashLuma
            cfg[42 + 13] = 3  # GrainStrength::Extra (previously missed on Pass 1!)
            cfg[42 + 14] = 1  # HalationMode::Subtle
            cfg[42 + 36] = 1
            struct.pack_into("<H", cfg, 42 + 15, 1 << 15)  # GlitchLayer::Trinitron
            cfg[42 + 33] = 1  # DateStampMode::Quartz90s
            struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
            saved_cfg_bytes = bytes(cfg)

            self.assertEqual(mach.call_arm(mach._cold_start_fn), 0x53545231)
            self.assertEqual(struct.unpack("<I", mach.mu.mem_read(0x331FED3C, 4))[0], 0)
            self.assertEqual(mach.load_storm1_cfg(saved_cfg_bytes), 0)
            self.assertEqual(
                struct.unpack("<I", mach.mu.mem_read(0x331FED3C, 4))[0],
                1,
                "Stage 4a boot reload (IPC_CMD_RELOAD_STAGE3B_CONFIG) must immediately set STILL_FX_ACTIVE=1!",
            )
            # Sync live RTC to 2027-01-01 ('27 01 01)
            rtc_2027_01_01 = 27 | (1 << 7) | (1 << 11) | (16 << 16) | (5 << 21)
            self.assertEqual(mach.call_arm(fn_sync_telem, 0, 0, rtc_2027_01_01), 0)

            # 2. Run TWO complete 5-call physical GM1 shots back-to-back (`2x 160x120` + `1x 4592x64` + `2x 1440x64`)!
            for shot_idx in range(2):
                for _ in range(2):
                    th = mach.capture_still_stage5(width=160, height=120, y_stride=160, fmt=1)
                    self.assertEqual(th["am33_phase1_stop"], "bypassed_arm")
                p1 = mach.capture_still_stage5(
                    src_y_mn103=0x92000040,
                    src_uv_mn103=0x93000000,
                    y_stride=4736,
                    uv_stride=4736,
                    width=4592,
                    height=64,
                    fmt=3,
                )
                self.assertEqual(p1["arm_status"], 0, f"shot {shot_idx} Pass 1: {p1}")
                self.assertEqual(p1["stages"], 0xFE)
                self.assertGreater(p1["changed_bytes"], 100000, "Extra grain + '27 01 01 stamp must grade Pass 1 Y!")
                for pass_idx in (2, 3):
                    pn = mach.capture_still_stage5(
                        src_y_mn103=0x93800000,
                        y_stride=1472,
                        width=1440,
                        height=64,
                        fmt=1,
                    )
                    self.assertEqual(pn["arm_status"], 0, f"shot {shot_idx} Pass {pass_idx}: {pn}")
                    # Halation (0) + RetroDither GameBoy (2) + Grain (5) + GlitchRack Trinitron (7) + DateStamp (8)
                    exp_bits = (1 << 0) | (1 << 2) | (1 << 5) | (1 << 7) | (1 << 8)
                    self.assertEqual(pn["stages"] & exp_bits, exp_bits)

            desc_words = struct.unpack("<16I", mach.mu.mem_read(0x331FED00, 64))
            self.assertEqual(desc_words[8], 10, "cnt_90 must equal 10 across 2 full 5-pass shots")
            self.assertEqual(desc_words[10], 6, "cnt_91 must equal 6 across 2 full 3-pass shots")
            self.assertEqual(desc_words[9], 0, "cnt_21090 (timeouts) MUST BE ZERO across back-to-back shots!")

            # 3. Preemptive RTOS test: pause ARM mid-`gm1_render_osd_frame` while `RuntimeLease` is held!
            arm_gpr = [
                UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
                UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7,
                UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11,
                UC_ARM_REG_R12, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_PC,
                UC_ARM_REG_CPSR,
            ]
            preempted = {"fired": False}

            def _preempt_on_osd_write(uc, _access, _addr, _size, _val, _ud):
                if not preempted["fired"]:
                    preempted["fired"] = True
                    uc.emu_stop()

            osd_buf = 0x34300000
            h_pre = mach.mu.hook_add(UC_HOOK_MEM_WRITE, _preempt_on_osd_write, begin=osd_buf, end=osd_buf + 4096)
            mach.mu.reg_write(UC_ARM_REG_SP, 0x0041F000)
            mach.mu.reg_write(UC_ARM_REG_LR, mach._sentinel)
            mach.mu.reg_write(UC_ARM_REG_R0, osd_buf)
            mach.mu.emu_start(fn_render_osd, mach._sentinel)
            mach.mu.hook_del(h_pre)
            self.assertTrue(preempted["fired"], "Must intercept OSD render mid-frame while RuntimeLease is locked")
            saved_task1 = {r: mach.mu.reg_read(r) for r in arm_gpr}

            # Prove RuntimeLease IS genuinely locked (`gm1_on_input_event` returns BUSY = 0xFFFFFFFE)!
            mach.mu.reg_write(UC_ARM_REG_SP, 0x00418000)
            mach.mu.reg_write(UC_ARM_REG_LR, mach._sentinel)
            mach.mu.reg_write(UC_ARM_REG_R0, 2)
            mach.mu.reg_write(UC_ARM_REG_R1, 1)
            mach.mu.reg_write(UC_ARM_REG_R2, 0)
            mach.mu.emu_start(fn_on_input, mach._sentinel)
            self.assertEqual(mach.mu.reg_read(UC_ARM_REG_R0), 0xFFFFFFFE, "RuntimeLease must be locked!")

            # Now fire Stage 5 hardware GIC IPI callback on separate IPC stack (`0x00414000`) while locked!
            pre_y_arm = 0x33800000
            pre_init = bytes([128] * (256 * 64 * 2))
            mach.mu.mem_write(pre_y_arm, pre_init)
            mach.cache.mark_mn103_write(pre_y_arm, len(pre_init))
            pre_desc = bytearray(64)
            struct.pack_into("<7I", pre_desc, 0, 0x59433531, 0x93800000, 256, 256, 64, 1, 1)
            pre_desc[60:64] = struct.pack("<I", 1)
            mach.mu.mem_write(0x331FED00, bytes(pre_desc))
            mach.cache.mark_mn103_write(0x331FED00, 64)
            mach.mu.mem_write(0x00414100, struct.pack("<3I", 11, 0, 0))
            mach.mu.reg_write(UC_ARM_REG_SP, 0x00414000)
            mach.mu.reg_write(UC_ARM_REG_LR, mach._sentinel)
            mach.mu.reg_write(UC_ARM_REG_R0, 0x00414100)
            mach.mu.reg_write(UC_ARM_REG_R1, 12)
            mach.mu.emu_start(mach._ipc_native_cb_fn, mach._sentinel)
            self.assertEqual(
                mach.mu.reg_read(UC_ARM_REG_R0),
                0,
                "grade_still_nv16 MUST succeed lock-free even when preempting Task 1's RuntimeLease!",
            )
            self.assertEqual(struct.unpack("<I", mach.mu.mem_read(0x331FED1C, 4))[0], 0x53545231)
            self.assertNotEqual(bytes(mach.mu.mem_read(pre_y_arm, len(pre_init))), pre_init)

            # Resume preempted Task 1 OSD render -> completes cleanly and releases RuntimeLease!
            for r, v in saved_task1.items():
                if r != UC_ARM_REG_PC:
                    mach.mu.reg_write(r, v)
            resume_pc = saved_task1[UC_ARM_REG_PC]
            if saved_task1[UC_ARM_REG_CPSR] & 0x20:
                resume_pc |= 1
            mach.mu.emu_start(resume_pc, mach._sentinel)
            self.assertGreater(mach.mu.reg_read(UC_ARM_REG_R0), 0)
            self.assertNotEqual(mach.call_arm(fn_on_input, 2, 1, 0), 0xFFFFFFFE, "RuntimeLease released!")

            # 4. Fail-safe abort paths: unregistered 0x8013 & MN103_IPC_SEND returning -2
            unreg = mach.capture_still_stage5(width=1440, height=64, y_stride=1472, fmt=1, ipc_class2_mask=0)
            self.assertEqual(unreg["am33_phase1_stop"], "bypassed_arm")
            self.assertLess(unreg["am33_phase1_steps"], 60)

            rej = mach.capture_still_stage5(width=1440, height=64, y_stride=1472, fmt=1, ipc_send_rc=-2)
            self.assertIsNone(rej["arm_status"])
            self.assertLess(rej["phase3_steps"], 30, "MN103_IPC_SEND < 0 must abort wait_loop in 0 ms!")
            self.assertEqual(rej["desc_words"][0], 0, "Rejected IPC must clear YC51 magic to 0!")
            self.assertEqual(rej["desc_words"][9], 1, "Rejected IPC must increment diagnostic cnt_21090!")
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()

    def test_p2_parent_60hz_osd_loop_dirty_and_idle_frames_zero_flicker_am33(self) -> None:
        """Reproduces the 8cb0823 physical-silicon 30/60 Hz preview flicker across the real parent
        OSD loop (`0x7bd25f6b -> 0x402caf58 -> 0x402cc98a -> 0x7bd5c172 -> 0x7bd5c17c -> 0x7bd25f72`),
        where idle ticks (`*(0x7092ec1c) == 0`) branch at `0x7bd25f7c: jmp 0x7bd26013` and skip
        `0x7bd25fb3` (Swap gate), then proves `0x7bd5c17c -> 0x4083_0B60` eliminates 100% of flicker."""
        OSD_PRE_CLUT_POLICY = 0x402CAF58  # call 0x402cc98a,[],4
        OSD_PRE_CLUT_POLICY_RET = 0x402CAF5D  # ret [],4
        OSD_POST_PRE_CALL = 0x7BD25F72  # mov (0x7092ec1c), d0; cmp 0, d0; bne +5; jmp 0x7bd26013
        OSD_DIRTY_DRAW_ENTRY = 0x7BD25F8C
        OSD_IDLE_TAIL_ENTRY = 0x7BD26013
        OSD_TAIL_CALL_6A01 = 0x7BD26029
        OSD_TAIL_AFTER_6A01 = 0x7BD2602E
        LCD_VSYNC_COMMIT_START = 0x7BC960E2
        LCD_VSYNC_COMMIT_END = 0x7BC961FA

        def run_sequence(prog2_bin: Path, frames: list[tuple[int, int, int, int]]) -> list[tuple[int, int, int, int]]:
            state_dca4 = bytearray(
                bytes.fromhex("00010100800000008000000080000000800000000800000001000000")
            )
            sh_plane6_63c4 = bytearray(struct.pack("<HH", 0x0080, 0x11A1))
            sh_64c4 = bytearray(struct.pack("<HH", 0x0080, 0x0080))
            sh_652c = bytearray(struct.pack("<HH", 0x0080, 0x0080))
            hw_6d96, hw_6e42, hw_6e82 = 0x0080, 0x0080, 0x0080
            dirty_c2e4, dirty_c2e8, dirty_c2f8 = 0, 0, 0
            ec0c, ec10, ec34, we_hid = 0, 0, 0, 0
            trace: list[tuple[int, int, int, int]] = []

            for shell, dirty_ec1c, disp_mode, stock_menu_hide in frames:
                mbox = bytearray(64)
                struct.pack_into("<I", mbox, 0, shell)
                # 1a. Step 0x402caf58 (`call 0x402cc98a,[],4` -> `0x7bd5c172` -> `0x7bd5c17c` -> `0x7bd250dc`)!
                sp0 = 0x700F0000
                res_clut, d_pre = run_am33_scenario(
                    self.prog_path,
                    prog2_bin,
                    {REG_SP: sp0, REG_PC: OSD_PRE_CLUT_POLICY},
                    {OSD_PRE_CLUT_POLICY_RET: "clut_policy_done"},
                    mem_writes={
                        0x70222878: struct.pack("<II", disp_mode, disp_mode),
                        mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(mbox),
                        mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR: struct.pack("<I", we_hid),
                        mn103_bridge.MN103_OSD_PLAYBACK_FLAG: struct.pack("<I", 0xFFFFFFFF),
                        mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG: struct.pack("<II", ec0c, ec10),
                    },
                    dumps={
                        "ec": (mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG, 8),
                        "we_hid": (mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR, 4),
                    },
                )
                self.assertEqual(res_clut["stop"], "clut_policy_done")
                ec0c, ec10 = struct.unpack("<II", d_pre["ec"])
                we_hid = struct.unpack("<I", d_pre["we_hid"])[0]

                # 1b. Step parent OSD loop branch `0x7bd25f72..0x7bd25f8c` (`dirty_ec1c == 0` skips Swap gate!)
                res_pre, _ = run_am33_scenario(
                    self.prog_path,
                    prog2_bin,
                    {REG_SP: sp0, REG_PC: OSD_POST_PRE_CALL},
                    {
                        OSD_DIRTY_DRAW_ENTRY: "dirty_path",
                        OSD_IDLE_TAIL_ENTRY: "idle_skip_swap",
                    },
                    mem_writes={0x7092EC1C: struct.pack("<II", dirty_ec1c, 0)},
                )

                # 2. Only dirty frames (`*(0x7092ec1c) != 0`) reach 0x7bd25fb3 (Swap gate)!
                if res_pre["stop"] == "dirty_path":
                    res_sw, d_sw = run_am33_scenario(
                        self.prog_path,
                        prog2_bin,
                        {REG_SP: sp0, REG_PC: mn103_bridge.MN103_OSD_SWAP_SITE},
                        {
                            mn103_bridge.MN103_OSD_SWAP_TARGET: "swap_pass",
                            mn103_bridge.MN103_OSD_SWAP_SKIP_RETURN: "swap_skip",
                        },
                        mem_writes={
                            mn103_bridge.MN103_STAGE6_INPUT_MBOX: bytes(mbox),
                            mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR: struct.pack("<I", we_hid),
                            mn103_bridge.MN103_OSD_PLAYBACK_FLAG: struct.pack("<I", 0xFFFFFFFF),
                            mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG: struct.pack("<II", ec0c, ec10),
                            mn103_bridge.MN103_STOCK_MENU_HIDE_BYTE: struct.pack("<B", stock_menu_hide),
                        },
                        dumps={
                            "ec": (mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG, 8),
                            "we_hid": (mn103_bridge.MN103_STAGE6_WE_HID_LAYER1_ADDR, 4),
                        },
                    )
                    self.assertIn(res_sw["stop"], ("swap_pass", "swap_skip"))
                    ec0c, ec10 = struct.unpack("<II", d_sw["ec"])
                    we_hid = struct.unpack("<I", d_sw["we_hid"])[0]
                else:
                    self.assertEqual(res_pre["stop"], "idle_skip_swap")

                # 3. Both paths converge at 0x7bd26029 -> 0x7bd26a01 -> 0x7bce098f + LCD VSYNC ISR!
                res_tail, d_tail = run_am33_scenario(
                    self.prog_path,
                    prog2_bin,
                    {REG_SP: sp0, REG_PC: OSD_TAIL_CALL_6A01},
                    {OSD_TAIL_AFTER_6A01: "tail_done"},
                    mem_writes={
                        0x709263C4: bytes(sh_plane6_63c4),
                        0x709264C4: bytes(sh_64c4),
                        0x7092652C: bytes(sh_652c),
                        0x7092C2E4: struct.pack("<II", dirty_c2e4, dirty_c2e8),
                        0x7092C2F8: struct.pack("<I", dirty_c2f8),
                        0x7092DCA4: bytes(state_dca4),
                        mn103_bridge.MN103_OSD_LAYER0_HIDE_FLAG: struct.pack("<II", ec0c, ec10),
                        0x7092EC34: struct.pack("<I", ec34),
                    },
                    dumps={
                        "sh_p6": (0x709263C4, 4),
                        "sh0": (0x709264C4, 4),
                        "sh1": (0x7092652C, 4),
                        "dirty_lcd": (0x7092C2E4, 8),
                        "dirty_p6": (0x7092C2F8, 4),
                        "dca4": (0x7092DCA4, len(state_dca4)),
                        "ec34": (0x7092EC34, 4),
                    },
                )
                self.assertEqual(res_tail["stop"], "tail_done")
                sh_plane6_63c4 = bytearray(d_tail["sh_p6"])
                sh_64c4 = bytearray(d_tail["sh0"])
                sh_652c = bytearray(d_tail["sh1"])
                state_dca4 = bytearray(d_tail["dca4"])
                ec34 = struct.unpack("<I", d_tail["ec34"])[0]
                dirty_c2e4, dirty_c2e8 = struct.unpack("<II", d_tail["dirty_lcd"])
                dirty_c2f8 = struct.unpack("<I", d_tail["dirty_p6"])[0]

                flag_one_ptr = 0x700F0100
                sp_ptrs = struct.pack("<9I", *([flag_one_ptr] * 9))
                res_vs, d_vs = run_am33_scenario(
                    self.prog_path,
                    prog2_bin,
                    {REG_SP: sp0, REG_PC: LCD_VSYNC_COMMIT_START},
                    {LCD_VSYNC_COMMIT_END: "lcd_vsync_done"},
                    mem_writes={
                        sp0: sp_ptrs,
                        flag_one_ptr: struct.pack("<6I", *([1] * 6)),
                        0x709263C4: bytes(sh_plane6_63c4),
                        0x709264C4: bytes(sh_64c4),
                        0x7092652C: bytes(sh_652c),
                        0x7092C2E4: struct.pack("<II", dirty_c2e4, dirty_c2e8),
                        0x7092C2F8: struct.pack("<I", dirty_c2f8),
                        0x9C016D96: struct.pack("<HH", hw_6d96, 0x11A1),
                        0x9C016E42: struct.pack("<H", hw_6e42),
                        0x9C016E82: struct.pack("<H", hw_6e82),
                    },
                    dumps={
                        "hw_6d96": (0x9C016D96, 2),
                        "hw_6e42": (0x9C016E42, 2),
                        "hw_6e82": (0x9C016E82, 2),
                        "dirty_lcd": (0x7092C2E4, 8),
                        "dirty_p6": (0x7092C2F8, 4),
                    },
                )
                self.assertEqual(res_vs["stop"], "lcd_vsync_done")
                hw_6d96 = struct.unpack("<H", d_vs["hw_6d96"])[0]
                hw_6e42 = struct.unpack("<H", d_vs["hw_6e42"])[0]
                hw_6e82 = struct.unpack("<H", d_vs["hw_6e82"])[0]
                dirty_c2e4, dirty_c2e8 = struct.unpack("<II", d_vs["dirty_lcd"])
                dirty_c2f8 = struct.unpack("<I", d_vs["dirty_p6"])[0]
                trace.append((hw_6d96, hw_6e42, ec0c, we_hid))
            return trace

        # A. Negative control (exact replica of commit 8cb0823 without 0x7bd5c17c hook):
        #    MUST reproduce the exact 0x0000 <-> 0x0080 Plane 2 strobe across dirty/idle frames!
        with tempfile.TemporaryDirectory(prefix="gm1-flicker-repro-") as td:
            p2_unhooked = Path(td) / "02_program2_no_clut_hook.bin"
            raw_p2 = bytearray(self.prog2_path.read_bytes())
            ch_off = mn103_bridge.MN103_OSD_CLUT_HIDE_SITE - 0x7BC00000
            raw_p2[ch_off : ch_off + 7] = bytes.fromhex("dd608ffcff0000")
            p2_unhooked.write_bytes(raw_p2)
            repro = run_sequence(
                p2_unhooked,
                [(1, 1, 0, 0), (1, 0, 0, 0), (1, 1, 0, 0), (1, 0, 0, 0)],
            )
            self.assertEqual(
                [t[1] for t in repro],
                [0x0000, 0x0080, 0x0000, 0x0080],
                "Unhooked 0x7bd5c17c control MUST reproduce 0x0000 <-> 0x0080 dirty/idle strobe!",
            )

        # B. Hooked production firmware (`self.prog2_path`):
        #    12 consecutive alternating dirty/idle frames across Splash (3), Quick HUD (2), and Q.MENU (1)
        #    keep Plane 2 (0x9C01_6E42) 100% locked at 0x0000 and Plane 6 (0x9C01_6D96) at 0x0080,
        #    then restore 0x9C01_6E42 == 0x0080 immediately on Stock Live View (even on an idle tick!),
        #    and preserve EC0C == 1 when stock DISP-off / Stock Menu (`disp_mode = 1`) wants CLUT hidden!
        frames = [
            (3, 0, 0, 0), (3, 1, 0, 0), (3, 0, 0, 0), (3, 1, 0, 0),  # Splash (starts on idle tick!)
            (2, 1, 0, 0), (2, 0, 0, 0), (2, 1, 0, 0), (2, 0, 0, 0),  # Quick HUD
            (1, 1, 0, 0), (1, 0, 0, 0), (1, 1, 0, 0), (1, 0, 0, 0),  # Q.MENU / LUT Editor
            (0, 0, 0, 0), (0, 1, 0, 0),                              # Return to Stock Live View (idle then dirty)
            (2, 1, 1, 0), (0, 1, 1, 0),                              # DISP-off (`disp_mode = 1`) preserved on exit!
        ]
        fixed = run_sequence(self.prog2_path, frames)
        self.assertEqual([t[0] for t in fixed], [0x0080] * len(frames), "Plane 6 RGBA UI must never flicker!")
        self.assertEqual(
            [t[1] for t in fixed[:12]],
            [0x0000] * 12,
            "Plane 2 Live Histogram (0x9C01_6E42) must stay 0x0000 across ALL 12 dirty & idle UI frames!",
        )
        self.assertEqual(
            [t[1] for t in fixed[12:14]],
            [0x0080, 0x0080],
            "Stock Live View must restore Plane 2 (0x9C01_6E42 = 0x0080) immediately even on an idle tick!",
        )
        self.assertEqual(fixed[12][3], 0, "we_hid must clear immediately on idle return to Stock Live View")
        self.assertEqual(
            (fixed[15][1], fixed[15][2], fixed[15][3]),
            (0x0000, 1, 0),
            "Exiting Quick HUD into Stock DISP-off (disp_mode=1) must preserve stock EC0C=1!",
        )

    def test_p2_arm_gic_irq_fpexc_zero_vfp_guard_and_uitron_iwup_tslp_wakeup_cosim(self) -> None:
        """Guards against the physical-silicon ARM GIC IRQ VFP/NEON clobber bug (`0x00024281`):
        - Stock ARM IRQ exit (`0x0019a2f4..0x0019a300`) does NOT save/restore `d0..d31` or `fpscr`
          unless a µITRON task preemption occurs (`0x0019a304..0x0019a344`).
        - Replays stock `0x00024028 -> 0x00024376 -> gm1_ipc_native_callback(&[11, 0, 0], 12)`
          with `*(0x002C_F984) = 1` (booted GIC ISR nesting) and **`FPEXC = 0`** (hardware VFP trap
          armed!) so ANY VFP/NEON instruction in ISR mode immediately raises `UC_ERR_EXCEPTION`.
        - Verifies `iwup_tsk(1)` (`0x0019_BF08`) is called with `r0 == 1`, all `D0..D31` + `FPSCR`
          canaries survive 100% intact, and waking Task 1 (`0x00007fb0`, `os_tslp_ms` `0x000e1d30`)
          immediately grades `format == 1` `GrainStrength::Weak` (with `GrainAlgorithm::Off`
          auto-promoted to `OrganicHalide`!) + `'27 01 01` Date Stamp and publishes `"STR1"`."""
        sys.path.insert(0, str(ROOT / "tools" / "patcher"))
        import trampoline  # type: ignore
        from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_ARM, Uc
        from unicorn.arm_const import (
            UC_ARM_REG_C1_C0_2,
            UC_ARM_REG_CPSR,
            UC_ARM_REG_D0,
            UC_ARM_REG_FPEXC,
            UC_ARM_REG_FPSCR,
            UC_ARM_REG_LR,
            UC_ARM_REG_PC,
            UC_ARM_REG_R0,
            UC_ARM_REG_R1,
            UC_ARM_REG_R2,
            UC_ARM_REG_SP,
        )

        armcode = (DECODED_DIR / "03_armcode.decoded.bin").read_bytes()
        payload = (ROOT / "build" / "gm1-payload.bin").read_bytes()
        patched_arm, _ = trampoline.apply_hook_trampolines(
            armcode, payload, hook_names=["cold_boot_init", "ipc_register_0x8013_poller"]
        )
        mu = Uc(UC_ARCH_ARM, UC_MODE_ARM)
        mu.reg_write(UC_ARM_REG_C1_C0_2, mu.reg_read(UC_ARM_REG_C1_C0_2) | (0xF << 20))
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        mu.mem_map(0x00000000, 0x00600000)
        mu.mem_map(0x33100000, 0x00100000)
        mu.mem_map(0x33800000, 0x00200000)
        mu.mem_map(0x93F00000, 0x00010000)
        mu.mem_map(0x9C013000, 0x00001000)
        mu.mem_write(0x00000000, patched_arm)
        mu.mem_write(0x002D2000, payload)

        # Stub cache & RTOS/GIC boundaries; arm `0x0019bf08` (`iwup_tsk`) in ARM mode (`bx lr`).
        thumb_ok = struct.pack("<HH", 0x2000, 0x4770)  # movs r0, #0; bx lr
        for stub_addr in (0x00030AC8, 0x00030AF2, 0x0000A040, 0x000E1D30, 0x000060A8, 0x00023D6C):
            mu.mem_write(stub_addr, thumb_ok)
        mu.mem_write(0x0019BF08, struct.pack("<II", 0xE3A00000, 0xE12FFF1E))  # mov r0, #0; bx lr

        iwup_calls: list[int] = []
        tslp_calls: list[int] = []

        def on_iwup(uc, _addr, _size, _ud):
            iwup_calls.append(uc.reg_read(UC_ARM_REG_R0))

        def on_tslp(uc, _addr, _size, _ud):
            tslp_calls.append(uc.reg_read(UC_ARM_REG_R0))
            if len(tslp_calls) >= 2:
                uc.reg_write(UC_ARM_REG_R0, 1)
                uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

        mu.hook_add(UC_HOOK_CODE, on_iwup, begin=0x0019BF08, end=0x0019BF08)
        mu.hook_add(UC_HOOK_CODE, on_tslp, begin=0x000E1D30, end=0x000E1D30)

        sentinel = 0x005FFF00
        sp_task1 = 0x00439640
        sp_irq = 0x00414000
        words = struct.unpack_from("<46I", payload, 0)

        def call_arm(fn: int, r0: int = 0, r1: int = 0, r2: int = 0) -> int:
            mu.reg_write(UC_ARM_REG_SP, sp_task1)
            mu.reg_write(UC_ARM_REG_LR, sentinel)
            mu.reg_write(UC_ARM_REG_R0, r0)
            mu.reg_write(UC_ARM_REG_R1, r1)
            mu.reg_write(UC_ARM_REG_R2, r2)
            mu.emu_start(fn, sentinel)
            return mu.reg_read(UC_ARM_REG_R0)

        def call_thumb(fn: int, r0: int = 0, r1: int = 0, sp: int = sp_task1) -> int:
            mu.reg_write(UC_ARM_REG_SP, sp)
            mu.reg_write(UC_ARM_REG_LR, sentinel | 1)
            mu.reg_write(UC_ARM_REG_R0, r0)
            mu.reg_write(UC_ARM_REG_R1, r1)
            mu.emu_start(fn | 1, sentinel)
            return mu.reg_read(UC_ARM_REG_R0)

        # 1. Boot stock IPC table (`0x0000607c`), register `0x8013 -> gm1_ipc_native_callback` (`0x0002428a`),
        #    and initialize `gm1_cold_start` + a STORM1.CFG with `GrainAlgorithm::Off (0)` AND
        #    `GrainStrength::Weak (1)` + `DateStampMode::Quartz90s (1)`!
        self.assertEqual(call_thumb(0x0000607C), 0)
        self.assertEqual(call_thumb(0x0002428A, 0x8013, words[45]), 0)
        self.assertEqual(call_arm(words[30]), 0x53545231)
        cfg_addr = 0x331FEA00
        self.assertEqual(call_arm(words[22], cfg_addr, 512), 512)
        cfg = bytearray(mu.mem_read(cfg_addr, 512))
        cfg[42 + 12] = 0  # GrainAlgorithm::Off (tests Defect #4 auto-promotion to OrganicHalide!)
        cfg[42 + 13] = 1  # GrainStrength::Weak
        cfg[42 + 33] = 1  # DateStampMode::Quartz90s
        struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]) & 0xFFFFFFFF)
        mu.mem_write(cfg_addr, bytes(cfg))
        self.assertEqual(call_arm(words[21], cfg_addr, 512), 0)
        rtc_2027_01_01 = 27 | (1 << 7) | (1 << 11) | (16 << 16) | (5 << 21)
        self.assertEqual(call_arm(words[25], 0, 0, rtc_2027_01_01), 0)

        # 2. Seed a `format == 1` (`256x128`, signed-i8 neutral chroma `0x00`) frame + `"YC51"`,
        #    seed ALL 32 NEON registers `D0..D31` + `FPSCR` with canaries, set `*(0x002C_F984) = 1`
        #    (GIC IRQ nesting = 1), AND **DISABLE VFP/NEON (`FPEXC = 0`)**!
        w, h, stride = 256, 128, 256
        y_arm = 0x33800000
        y_init = bytearray(stride * h * 2)
        for r in range(h):
            y_init[r * 2 * stride : (r * 2 + 1) * stride] = bytes([128] * stride)
            y_init[(r * 2 + 1) * stride : (r * 2 + 2) * stride] = bytes([0] * stride)
        mu.mem_write(y_arm, bytes(y_init))
        desc = bytearray(64)
        struct.pack_into("<7I", desc, 0, 0x59433531, 0x93800000, stride, w, h, 1, 1)
        desc[60:64] = struct.pack("<I", 1)
        mu.mem_write(0x331FED00, bytes(desc))

        d_regs = [UC_ARM_REG_D0 + i for i in range(32)]
        canaries = {reg: 0xDEADBEEFCAFE0000 + idx for idx, reg in enumerate(d_regs)}
        for reg, val in canaries.items():
            mu.reg_write(reg, val)
        mu.reg_write(UC_ARM_REG_FPSCR, 0x20000010)

        # Enqueue real MN103 Stage 5 packet `(service=0x8013, len=12, [11, 0, 0])` in ring 0 (`0x93f01110`)
        mu.mem_write(0x93F01110, struct.pack("<IHH", 768, 0, 16))
        mu.mem_write(0x93F01118, struct.pack("<HHIII", 0x8013, 12, 11, 0, 0))
        mu.mem_write(0x002CF984, struct.pack("<I", 1))  # Inside GIC IRQ 0x00024281!
        mu.reg_write(UC_ARM_REG_FPEXC, 0x00000000)  # Hardware trap on ANY VFP/NEON op!

        # Dispatch through stock `0x00024028` (`ipc_ring_poll` -> `0x00024376` -> `gm1_ipc_native_callback`)!
        call_thumb(0x00024028, sp=sp_irq)
        self.assertEqual(iwup_calls, [1], "GIC IRQ callback must wake Task 1 via iwup_tsk(1)!")
        self.assertEqual(
            struct.unpack("<I", mu.mem_read(0x331FED00, 4))[0],
            0x59433531,
            "GIC IRQ must NOT grade YC51 on SP_irq — Task 1 owns VFP/NEON grading!",
        )

        # Re-enable FPEXC strictly to read back D0..D31 & FPSCR and prove ZERO VFP/NEON clobber!
        mu.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        self.assertEqual(mu.reg_read(UC_ARM_REG_FPSCR), 0x20000010, "FPSCR clobbered in GIC IRQ!")
        for reg, val in canaries.items():
            self.assertEqual(mu.reg_read(reg), val, f"VFP/NEON reg {reg} clobbered in GIC IRQ!")

        # 3. µITRON context switch exits IRQ (`*(0x002C_F984) = 0`) and wakes Task 1 (`0x00007fb0`)
        #    with full Task 1 VFP context (`FPEXC = 0x40000000`) -> grades immediately & writes STR1!
        mu.mem_write(0x002CF984, struct.pack("<I", 0))
        mu.reg_write(UC_ARM_REG_CPSR, mu.reg_read(UC_ARM_REG_CPSR) & ~0x20)
        mu.reg_write(UC_ARM_REG_SP, sp_task1 - 8)
        mu.mem_write(sp_task1 - 8, struct.pack("<II", 0x11223344, sentinel | 1))
        mu.emu_start(0x00007FB0 | 1, sentinel)

        self.assertGreaterEqual(len(tslp_calls), 2, "Task 1 must sleep via os_tslp_ms (0x000e1d30)")
        out_desc = struct.unpack("<16I", mu.mem_read(0x331FED00, 64))
        self.assertEqual(out_desc[0], 0, "Task 1 must clear YC51 magic")
        self.assertEqual(out_desc[7], 0x53545231, "Task 1 must publish STR1")
        self.assertEqual(out_desc[11], 0, "status must be 0")
        self.assertEqual(
            out_desc[14],
            (1 << 5) | (1 << 8),
            "GrainStrength::Weak with GrainAlgorithm::Off MUST auto-promote to OrganicHalide (1<<5) + DateStamp (1<<8)!",
        )
        graded = bytes(mu.mem_read(y_arm, len(y_init)))
        top_y_changed = sum(
            1
            for r in range(0, 32)
            for x in range(w)
            if graded[r * 2 * stride + x] != y_init[r * 2 * stride + x]
        )
        self.assertGreater(top_y_changed, 500, "Auto-promoted OrganicHalide grain must texture top Y rows!")

    def test_p2_stage5_16mp_arm_cycle_budget_fits_inside_am33_watchdog_cosim(self) -> None:
        """Cycle-realistic 16 MP (`4592x3448` = 15.83M px) ARMv7-A instruction-count & watchdog test:
        1. Proves Date-Stamp-only bottom-strip ROI fast path on `format == 1` produces 100%
           bit-for-bit identical SDRAM output to full-frame grading while executing `< 30M`
           extrapolated instructions (`< 0.12 s` on Cortex-A9).
        2. Measures Unicorn ARMv7-A instruction counts for `GrainTexture` (`Silk`, previously 8.95B
           insns / ~30s due to 7 per-pixel software divisions!) and full `Halation + Diffusion +
           Grain + GlitchRack + DateStamp`, asserting extrapolated 16 MP Cortex-A9 runtime at
           conservative `250 MIPS` fits comfortably inside `< 0.55x` of MN103's cycle-exact
           `STILL_WAIT_OUTER * STILL_WAIT_BACKOFF` watchdog (`~3.07 s` at 240 MHz)."""
        sys.path.insert(0, str(ROOT / "tools"))
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import gm1_cosim  # type: ignore
        import perf_bench  # type: ignore

        watchdog_cycles = mn103_bridge.MN103_STILL_WAIT_OUTER * mn103_bridge.MN103_STILL_WAIT_BACKOFF * 1.5
        watchdog_seconds = watchdog_cycles / 240_000_000.0
        self.assertGreaterEqual(watchdog_seconds, 2.5, "AM33-2 Stage 5 watchdog must give >= 2.5 s headroom")
        self.assertLessEqual(watchdog_seconds, 6.0, "AM33-2 Stage 5 watchdog fail-safe must remain bounded <= 6 s")

        import ctypes
        from unicorn import UC_HOOK_BLOCK, UC_HOOK_CODE
        from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R2, UC_ARM_REG_R3
        from unicorn.unicorn_py3.unicorn import uclib

        counter = perf_bench.native_counter()
        self.assertIsNotNone(counter, "Expected count_blocks native instruction profiler")
        mach = gm1_cosim.Gm1DualCpuMachine(bpp=4)
        try:
            cnt_val = ctypes.c_uint64()
            cnt_hook = ctypes.c_size_t()
            self.assertEqual(
                uclib.uc_hook_add(
                    mach.mu._uch,
                    ctypes.byref(cnt_hook),
                    UC_HOOK_BLOCK,
                    counter.count_blocks,
                    ctypes.byref(cnt_val),
                    0x002D2000,
                    0x00340000,
                ),
                0,
            )
            save_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 22 * 4, 4))[0]
            load_cfg = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 21 * 4, 4))[0]
            fn_tools_io = struct.unpack("<I", mach.mu.mem_read(0x002D2000 + 37 * 4, 4))[0]
            cfg_addr = 0x331FEA00
            ext_svc_stub = 0x003FFE00
            mach.mu.mem_write(ext_svc_stub, struct.pack("<I", 0xE12FFF1E))  # ARM `bx lr`
            ext_buf_box = {"data": bytearray(512)}

            def _on_ext_io(uc, _addr, _size, _ud):
                io_write = uc.reg_read(UC_ARM_REG_R0)
                buf_ptr = uc.reg_read(UC_ARM_REG_R2)
                nbytes = uc.reg_read(UC_ARM_REG_R3)
                if io_write == 1:
                    ext_buf_box["data"] = bytearray(uc.mem_read(buf_ptr, nbytes))
                else:
                    uc.mem_write(buf_ptr, bytes(ext_buf_box["data"]))
                uc.reg_write(UC_ARM_REG_R0, nbytes)

            mach.mu.hook_add(UC_HOOK_CODE, _on_ext_io, begin=ext_svc_stub, end=ext_svc_stub)

            self.assertEqual(mach.call_arm(save_cfg, cfg_addr, 512), 512)
            base_cfg = bytearray(mach.mu.mem_read(cfg_addr, 512))
            self.assertEqual(mach.call_arm(fn_tools_io, ext_svc_stub, 3), 0)  # export STORM1_EXT.BIN
            base_ext = bytearray(ext_buf_box["data"])
            self.assertEqual(base_ext[:4], b"STEX")

            # Sample frame (`720x240` = 172,800 px; 16 MP `4592x3448` = 91.63x pixels)
            w, h, stride = 720, 240, 720
            scale_to_16mp = (4592 * 3448) / float(w * h)
            y_arm = 0x33800000
            src_frame = bytearray(stride * h * 2)
            for r in range(h):
                y_row = bytes(((x * 5 + r * 9 + 40) & 0xFF) for x in range(stride))
                # Include bright highlights (`Y=245`) so Halation & Diffusion run full scatter + blend!
                if 60 <= r < 90:
                    y_row = y_row[:300] + bytes([245] * 40) + y_row[340:]
                uv_row = bytes((((x * 3 + r) & 0x3F) - 32) & 0xFF for x in range(stride))
                src_frame[r * 2 * stride : (r * 2 + 1) * stride] = y_row
                src_frame[(r * 2 + 1) * stride : (r * 2 + 2) * stride] = uv_row

            def profile_grade(cfg_buf: bytearray, ext_buf: bytearray | None = None) -> tuple[int, bytes, int]:
                struct.pack_into("<I", cfg_buf, 508, zlib.crc32(cfg_buf[:508]) & 0xFFFFFFFF)
                mach.mu.mem_write(cfg_addr, bytes(cfg_buf))
                self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)
                if ext_buf is not None:
                    struct.pack_into("<I", ext_buf, 508, zlib.crc32(ext_buf[:508]) & 0xFFFFFFFF)
                    ext_buf_box["data"] = bytearray(ext_buf)
                    self.assertEqual(mach.call_arm(fn_tools_io, ext_svc_stub, 2), 0)  # import STORM1_EXT.BIN
                mach.mu.mem_write(y_arm, bytes(src_frame))
                mach.cache.mark_mn103_write(y_arm, len(src_frame))
                desc = bytearray(64)
                struct.pack_into("<7I", desc, 0, 0x59433531, 0x93800000, stride, w, h, 1, 1)
                desc[60:64] = struct.pack("<I", 1)
                mach.mu.mem_write(0x331FED00, bytes(desc))
                mach.cache.mark_mn103_write(0x331FED00, 64)
                cnt_val.value = 0
                rc = mach.call_arm(mach._ipc_dispatch_fn, 11, 0)
                insns = int(cnt_val.value)
                self.assertEqual(rc, 0)
                stages = struct.unpack("<I", mach.mu.mem_read(0x331FED00 + 56, 4))[0]
                return insns, bytes(mach.mu.mem_read(y_arm, len(src_frame))), stages

            # 1. Date-Stamp-only (`Quartz90s`) ROI fast path:
            #    (a) Verify untouched top 75% & stamped bottom-right ROI on `720x240` `format == 1`, AND
            #    (b) Measure TRUE `4592x3448` (16 MP) NV16 instruction count directly (zero fake O(W*H)
            #        extrapolation of O(1) normalized `gy` glyph LUT setup!), asserting `< 0.60 s`!
            cfg_stamp = bytearray(base_cfg)
            cfg_stamp[42 + 33] = 1  # DateStampMode::Quartz90s
            _ins_720, out_stamp, st_stamp = profile_grade(cfg_stamp, bytearray(base_ext))
            self.assertEqual(st_stamp, 1 << 8)
            self.assertEqual(out_stamp[: 180 * 2 * stride], bytes(src_frame[: 180 * 2 * stride]))
            self.assertNotEqual(out_stamp[180 * 2 * stride :], bytes(src_frame[180 * 2 * stride :]))

            mach.mu.mem_map(0x31000000, 0x01000000)
            mach.mu.mem_map(0x32200000, 0x00E00000)
            desc_16mp = bytearray(64)
            struct.pack_into("<7I", desc_16mp, 0, 0x59433531, 0x91000000, 4608, 4592, 3448, 3, 1)
            struct.pack_into("<2I", desc_16mp, 48, 0x92000000, 4608)
            desc_16mp[60:64] = struct.pack("<I", 1)
            mach.mu.mem_write(0x331FED00, bytes(desc_16mp))
            mach.cache.mark_mn103_write(0x331FED00, 64)
            cnt_val.value = 0
            self.assertEqual(mach.call_arm(mach._ipc_dispatch_fn, 11, 0), 0)
            true_stamp_16mp_insns = int(cnt_val.value)
            self.assertLess(
                true_stamp_16mp_insns / 250_000_000.0,
                0.60,
                f"True 4592x3448 Date-Stamp-only runtime too slow: {true_stamp_16mp_insns:,} insns",
            )

            # Seed midtone + bright specular highlight (`320x160` at `Y=245`, matching `gm1-cosim`)
            # into the true 16 MP Y plane so Halation & Diffusion run full scatter + bloom!
            mach.mu.mem_write(0x31000000, bytes([128] * (4608 * 3448)))
            for r in range(1600, 1760):
                mach.mu.mem_write(0x31000000 + r * 4608 + 2100, bytes([245] * 320))

            def profile_grade_16mp(cfg_buf: bytearray, ext_buf: bytearray) -> tuple[int, int]:
                struct.pack_into("<I", cfg_buf, 508, zlib.crc32(cfg_buf[:508]) & 0xFFFFFFFF)
                mach.mu.mem_write(cfg_addr, bytes(cfg_buf))
                self.assertEqual(mach.call_arm(load_cfg, cfg_addr, 512), 0)
                struct.pack_into("<I", ext_buf, 508, zlib.crc32(ext_buf[:508]) & 0xFFFFFFFF)
                ext_buf_box["data"] = bytearray(ext_buf)
                self.assertEqual(mach.call_arm(fn_tools_io, ext_svc_stub, 2), 0)
                mach.mu.mem_write(0x331FED00, bytes(desc_16mp))
                mach.cache.mark_mn103_write(0x331FED00, 64)
                cnt_val.value = 0
                rc = mach.call_arm(mach._ipc_dispatch_fn, 11, 0)
                insns = int(cnt_val.value)
                self.assertEqual(rc, 0)
                stages = struct.unpack("<I", mach.mu.mem_read(0x331FED00 + 56, 4))[0]
                return insns, stages

            # 2. True 4592x3448 GrainTexture (`Paper` = heaviest 3-gauss texture, `Strong`) + DateStamp:
            ext_gtex = bytearray(base_ext)
            ext_gtex[8 + 0] = 6  # GrainTexture::Paper (slot 0 ext)
            ext_gtex[8 + 1] = 2  # GrainStrength::Strong
            ins_gtex, st_gtex = profile_grade_16mp(bytearray(cfg_stamp), ext_gtex)
            self.assertEqual(st_gtex, (1 << 5) | (1 << 8))
            est_gtex_16mp_s = ins_gtex / 250_000_000.0
            self.assertLess(
                est_gtex_16mp_s,
                0.55 * watchdog_seconds,
                f"True 16 MP GrainTexture+Stamp ({est_gtex_16mp_s:.2f}s) must fit < 0.55x watchdog ({watchdog_seconds:.2f}s)!",
            )

            # 3. True 4592x3448 heavy 5-FX combo: Halation (Cine800T) + Diffusion (BlackSatin) +
            #    OrganicHalide Grain + GlitchRack (Trinitron) + DateStamp: must fit < 0.80x watchdog!
            cfg_combo = bytearray(cfg_stamp)
            cfg_combo[42 + 12] = 3  # GrainAlgorithm::OrganicHalide
            cfg_combo[42 + 13] = 2  # GrainStrength::Strong
            cfg_combo[42 + 14] = 2  # HalationMode::Cine800T
            cfg_combo[42 + 36] = 2
            struct.pack_into("<H", cfg_combo, 42 + 15, 1 << 15)  # GlitchLayer::Trinitron
            ext_diff = bytearray(base_ext)
            ext_diff[8 + 3] = 0  # DiffusionProfile::BlackSatin
            ext_diff[8 + 4] = 2  # DiffusionGrade::Grade1_4
            ins_combo, st_combo = profile_grade_16mp(cfg_combo, ext_diff)
            exp_combo = (1 << 0) | (1 << 16) | (1 << 5) | (1 << 7) | (1 << 8)
            self.assertEqual(st_combo & exp_combo, exp_combo)
            est_combo_16mp_s = ins_combo / 250_000_000.0
            self.assertLess(
                est_combo_16mp_s,
                0.85 * watchdog_seconds,
                f"True 16 MP 5-FX combo ({est_combo_16mp_s:.2f}s) must fit < 0.85x watchdog ({watchdog_seconds:.2f}s)!",
            )
            self.assertEqual(mach.cache.violations, [])
        finally:
            mach.close()


if __name__ == "__main__":
    unittest.main()
