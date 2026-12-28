"""End-to-end tests for `tools/patcher/build_fw.py` packaging and checksum verification."""
from __future__ import annotations

from pathlib import Path
import struct
import sys
import tempfile
import unittest
import zlib

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "patcher"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_fw  # type: ignore  # noqa: E402
import compare_fw  # type: ignore  # noqa: E402
from _artifacts import SKIP_REASON, firmware_artifacts_available  # noqa: E402


class TestSyntheticCave(unittest.TestCase):
    def test_exact_fit_and_invalid_ranges(self) -> None:
        symbols = {"code_caves": {"armcode_03": [{"aligned_start": "0x04", "aligned_bytes": 8}]}}
        inject = build_fw.inject_payload_into_armcode
        self.assertEqual(inject(b"head" + bytes(8), b"12345678", symbols),
                         (b"head12345678", 4, 8))
        for source, payload, reason in [
            (bytes(16), bytes(9), "exceeds code cave"),
            (bytes(11), bytes(8), "exceeds 03_armcode"),
            (bytes(11) + b"x", bytes(8), "not zero-filled"),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                inject(source, payload, symbols)

    def test_extend_arm_boot_copy_end_guards(self) -> None:
        buf = bytearray(0x300)
        struct.pack_into("<I", buf, build_fw.ARMCODE_BOOT_NOR_BASE_OFF, build_fw.STOCK_ARMCODE_NOR_BASE)
        struct.pack_into("<I", buf, build_fw.ARMCODE_BOOT_DATA_END_OFF, build_fw.STOCK_ARMCODE_DATA_END)
        struct.pack_into("<I", buf, build_fw.ARMCODE_BOOT_BSS_START_OFF, build_fw.STOCK_ARMCODE_BSS_START)
        patched, info = build_fw.extend_arm_boot_copy_end(bytes(buf), 0x002D2001)
        self.assertEqual(struct.unpack_from("<I", patched, build_fw.ARMCODE_BOOT_DATA_END_OFF)[0], 0x002D2004)
        self.assertEqual(info["orig"], "0x002d16b8")
        self.assertEqual(info["patched"], "0x002d2004")

        with self.assertRaisesRegex(ValueError, "outside"):
            build_fw.extend_arm_boot_copy_end(bytes(buf), 0x00340004)
        bad = bytearray(buf)
        struct.pack_into("<I", bad, build_fw.ARMCODE_BOOT_DATA_END_OFF, 0x12345678)
        with self.assertRaisesRegex(ValueError, "Unexpected 03_armcode boot-loader"):
            build_fw.extend_arm_boot_copy_end(bytes(bad), 0x002D2004)

    def test_cold_boot_bridge_trampoline_encoding_and_conflict_guards(self) -> None:
        import trampoline  # type: ignore

        arm = bytearray(0x00340000)
        arm[trampoline.STOCK_MAIN_ADDR : trampoline.STOCK_MAIN_ADDR + 8] = bytes.fromhex(
            trampoline.STOCK_MAIN_ORIG_HEX
        )
        words = [0] * 45
        words[0] = 0x53545231
        words[30] = 0x002D4000  # synthetic gm1_cold_start
        payload = struct.pack("<45I", *words)

        # Stage 0 passthrough: 80-byte cache-coherent bridge at 0x00293674
        p0, r0 = trampoline.apply_hook_trampolines(bytes(arm), payload, ["cold_boot_passthrough"])
        self.assertEqual([r["name"] for r in r0], ["cold_boot_passthrough"])
        self.assertEqual(r0[0]["stub_bytes"], 80)
        self.assertEqual(r0[0]["stub_end"], trampoline.COLD_BOOT_STUB_ADDR + 80)
        self.assertEqual(
            p0[trampoline.STOCK_MAIN_ADDR : trampoline.STOCK_MAIN_ADDR + 8],
            trampoline.encode_thumb2_abs_jump_to_arm(
                trampoline.STOCK_MAIN_ADDR, trampoline.COLD_BOOT_STUB_ADDR
            ),
        )

        # Stage 1 init: 92-byte cache-coherent bridge embedding word 30 (gm1_cold_start)
        p1, r1 = trampoline.apply_hook_trampolines(bytes(arm), payload, ["cold_boot_init"])
        self.assertEqual(r1[0]["stub_bytes"], 92)
        self.assertEqual(r1[0]["call_arm_fn"], "0x002d4000")
        self.assertEqual(
            struct.unpack_from("<I", p1, trampoline.COLD_BOOT_STUB_ADDR + 0x4C)[0],
            0x002D4000,
        )

        # Conflicting hooks targeting 0x00005d68 must be rejected
        with self.assertRaisesRegex(ValueError, "Conflicting hooks"):
            trampoline.apply_hook_trampolines(
                bytes(arm), payload, ["cold_boot_passthrough", "cold_boot_init"]
            )

        # ipc_register_0x8013 (0x00007fb0 -> 0x0033FE40) composes cleanly with cold_boot_init
        arm[trampoline.STOCK_TASK1_TAIL_ADDR : trampoline.STOCK_TASK1_TAIL_ADDR + 8] = (
            bytes.fromhex(trampoline.STOCK_TASK1_TAIL_ORIG_HEX)
        )
        words46 = words + [0x002D5000]  # synthetic word 45 (gm1_ipc_native_callback)
        payload46 = struct.pack("<46I", *words46)
        p2, r2 = trampoline.apply_hook_trampolines(
            bytes(arm), payload46, ["cold_boot_init", "ipc_register_0x8013"]
        )
        self.assertEqual([r["name"] for r in r2], ["cold_boot_init", "ipc_register_0x8013"])
        self.assertEqual(r2[1]["stub_addr"], "0x0033fe40")
        self.assertEqual(r2[1]["stub_bytes"], 40)
        self.assertEqual(r2[1]["call_arm_fn"], "0x002d5000")
        self.assertEqual(
            struct.unpack_from("<II", p2, trampoline.IPC_REG_STUB_ADDR + 0x18),
            (0x8013, 0x002D5000),
        )

    def test_stage_presets_cover_phase_c_progression(self) -> None:
        self.assertEqual(tuple(build_fw.STAGE_PRESETS.keys()), ("0a", "0b", "1", "2", "3a", "3b", "4a"))
        self.assertTrue(build_fw.STAGE_PRESETS["0a"]["arm_only"])
        self.assertEqual(build_fw.STAGE_PRESETS["0a"]["hook_names"], [])
        self.assertTrue(build_fw.STAGE_PRESETS["0b"]["arm_only"])
        self.assertEqual(
            build_fw.STAGE_PRESETS["0b"]["hook_names"],
            ["cold_boot_passthrough", "ipc_register_0x8013"],
        )
        self.assertTrue(build_fw.STAGE_PRESETS["1"]["arm_only"])
        self.assertEqual(
            build_fw.STAGE_PRESETS["1"]["hook_names"],
            ["cold_boot_init", "ipc_register_0x8013"],
        )
        self.assertFalse(build_fw.STAGE_PRESETS["2"]["arm_only"])
        self.assertEqual(
            build_fw.STAGE_PRESETS["2"]["hook_names"],
            ["cold_boot_init", "ipc_register_0x8013"],
        )
        self.assertFalse(build_fw.STAGE_PRESETS["3a"]["arm_only"])
        self.assertTrue(build_fw.STAGE_PRESETS["3a"]["mn103_isp_lut_bridge"])
        self.assertFalse(build_fw.STAGE_PRESETS["3b"]["arm_only"])
        self.assertEqual(build_fw.STAGE_PRESETS["3b"]["mn103_slot"], -1)

        import mn103_bridge  # type: ignore

        stub_default = mn103_bridge.encode_mn103_isp_lut_bridge()
        stub_slot3 = mn103_bridge.encode_mn103_isp_lut_bridge(slot=3)
        stub_3b = mn103_bridge.encode_mn103_stage3b_photo_style_bridge()
        self.assertGreater(len(stub_slot3), len(stub_default))
        self.assertLessEqual(len(stub_slot3), mn103_bridge.MN103_BRIDGE_ENVELOPE)
        self.assertLessEqual(len(stub_3b), mn103_bridge.MN103_BRIDGE_ENVELOPE)
        self.assertIn(bytes.fromhex("fca852121070"), stub_3b)
        jmp5 = mn103_bridge.encode_mn103_jmp5(
            mn103_bridge.MN103_CONSTRUCTOR_TAIL_SITE, mn103_bridge.MN103_BRIDGE_ADDR
        )
        self.assertEqual(len(jmp5), 5)
        self.assertEqual(jmp5[0], 0xDC)
        with self.assertRaises(ValueError):
            mn103_bridge.encode_mn103_isp_lut_bridge(slot=15)


@unittest.skipUnless(firmware_artifacts_available(), SKIP_REASON)
class TestFirmwarePatcher(unittest.TestCase):
    def test_build_fw_emits_verified_container(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-patcher-test-") as td:
            out_dir = Path(td)
            manifest = build_fw.build_firmware(out_dir, skip_cargo_build=True)
            fw_path = out_dir / "GM1__V11.bin"
            self.assertTrue(fw_path.is_file())
            raw = fw_path.read_bytes()

            # Check outer CRC32
            stored_crc = struct.unpack_from("<I", raw, 0x40)[0]
            calc_crc = zlib.crc32(raw[0x200:]) & 0xFFFFFFFF
            self.assertEqual(stored_crc, calc_crc)

            # Check component count == 4 (program, guires, program2, armcode)
            self.assertEqual(struct.unpack_from("<I", raw, 0x2E8)[0], 4)
            self.assertEqual(set(manifest["components"].keys()), {"program", "guires", "program2", "armcode"})
            self.assertLessEqual(
                manifest["arm_payload"]["bytes"],
                manifest["arm_payload"]["code_cave_max_bytes"],
            )
            self.assertEqual(manifest["hooks"], [])
            self.assertFalse(manifest["arm_only"])

    def test_build_fw_arm_only_emits_single_component_container(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-patcher-armonly-") as td:
            out_dir = Path(td)
            manifest = build_fw.build_firmware(
                out_dir,
                skip_cargo_build=True,
                hook_names=["cold_boot_passthrough", "ipc_register_0x8013"],
                arm_only=True,
            )
            self.assertTrue(manifest["arm_only"])
            self.assertEqual(set(manifest["components"].keys()), {"armcode"})
            self.assertEqual(
                [h["name"] for h in manifest["hooks"]],
                ["cold_boot_passthrough", "ipc_register_0x8013"],
            )
            self.assertEqual(
                manifest["arm_payload"]["boot_copy_end_patch"]["patched"],
                "0x0033fe68",
            )
            fw_path = out_dir / "GM1__V11.bin"
            raw = fw_path.read_bytes()
            self.assertEqual(struct.unpack_from("<I", raw, 0x2E8)[0], 1)
            stored_crc = struct.unpack_from("<I", raw, 0x40)[0]
            self.assertEqual(stored_crc, zlib.crc32(raw[0x200:]) & 0xFFFFFFFF)
            rep = compare_fw.compare_stock_to_candidate(
                build_fw.OFFICIAL_FW, fw_path, verify_signature=True
            )
            self.assertEqual(
                rep["omitted_components"],
                ["program", "guires", "program2", "other", "eep"],
            )
            present = [c["name"] for c in rep["components"] if c["name"] not in rep["omitted_components"]]
            self.assertEqual(present, ["armcode"])

    def test_build_fw_with_opt_in_patch_hooks(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-patcher-hooks-") as td:
            out_dir = Path(td)
            manifest = build_fw.build_firmware(out_dir, skip_cargo_build=True, patch_hooks=True)
            hook_names = [h["name"] for h in manifest["hooks"]]
            self.assertEqual(hook_names, ["touch_hitbox"])
            fw_path = out_dir / "GM1__V11.bin"
            raw = fw_path.read_bytes()
            stored_crc = struct.unpack_from("<I", raw, 0x40)[0]
            calc_crc = zlib.crc32(raw[0x200:]) & 0xFFFFFFFF
            self.assertEqual(stored_crc, calc_crc)

    def test_verify_container_rejects_tampered_ciphertext_duplicates_overlaps_and_bad_dest(self) -> None:
        with tempfile.TemporaryDirectory(prefix="gm1-tamper-") as td:
            out_dir = Path(td)
            build_fw.build_firmware(out_dir, skip_cargo_build=True)
            raw = bytearray((out_dir / "GM1__V11.bin").read_bytes())
            off_dir = build_fw.parse_official_directory(build_fw.OFFICIAL_FW.read_bytes())
            # Decrypt all 4 plains to supply as expected_plains
            sys.path.insert(0, str(build_fw.VENDOR / "tools"))
            from panasonic_upd import parse  # type: ignore

            entries = parse(bytes(raw), expected_model="GM1", allow_unsigned=True)
            expected_plains = {
                e["name"]: build_fw.decrypt_component(
                    out_dir / "GM1__V11.bin",
                    e["field16_hex"],
                    int(e["file_offset"]),
                    int(e["size"]),
                    out_dir / f"plain_{e['name']}.bin",
                )
                for e in entries
            }
            expected_dests = {
                n: int(off_dir[n]["destination_offset_candidate"]) for n in expected_plains
            }

            def recrc(buf: bytearray) -> bytes:
                struct.pack_into("<I", buf, 0x40, zlib.crc32(buf[0x200:]) & 0xFFFFFFFF)
                return bytes(buf)

            # 1. Altered ciphertext in `guires` with recomputed outer CRC32 must be rejected.
            guires_e = next(e for e in entries if e["name"] == "guires")
            bad_ct = bytearray(raw)
            bad_ct[int(guires_e["file_offset"]) + 64] ^= 0x01
            with self.assertRaisesRegex(ValueError, "Round-trip decryption failed"):
                build_fw.verify_container(
                    recrc(bad_ct), expected_plains, out_dir, expected_destinations=expected_dests
                )

            # 2. Duplicate component entry name with recomputed outer CRC32 must be rejected.
            bad_dup = bytearray(raw)
            e1_off = build_fw.TABLE_OFFSET + build_fw.ENTRY_SIZE
            bad_dup[e1_off : e1_off + 12] = b"program".ljust(12, b"\x00")
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                build_fw.verify_container(
                    recrc(bad_dup), expected_plains, out_dir, expected_destinations=expected_dests
                )

            # 3. Unexpected destination offset with recomputed outer CRC32 must be rejected.
            bad_dst = bytearray(raw)
            struct.pack_into("<I", bad_dst, build_fw.TABLE_OFFSET + 20, 0x00DEAD00)
            with self.assertRaisesRegex(ValueError, "Unexpected destination"):
                build_fw.verify_container(
                    recrc(bad_dst), expected_plains, out_dir, expected_destinations=expected_dests
                )

            # 4. Overlapping file offset range with recomputed outer CRC32 must be rejected.
            bad_ovl = bytearray(raw)
            struct.pack_into("<I", bad_ovl, build_fw.TABLE_OFFSET + build_fw.ENTRY_SIZE + 12, 0x1000 - 0x200)
            with self.assertRaisesRegex(ValueError, "Overlapping"):
                build_fw.verify_container(
                    recrc(bad_ovl), expected_plains, out_dir, expected_destinations=expected_dests
                )

    def test_p03_stock_to_candidate_comparison_and_p15_stock_control_and_allowlist(self) -> None:
        # P1.5 Stock control: official vs official must yield zero diffs & pass empty allowlist.
        stock_report = compare_fw.compare_stock_to_candidate(
            build_fw.OFFICIAL_FW, build_fw.OFFICIAL_FW, verify_signature=True
        )
        self.assertTrue(stock_report["official_signature_verified"])
        self.assertEqual(stock_report["omitted_components"], [])
        self.assertEqual(len(stock_report["components"]), 6)
        self.assertTrue(all(c["changed_bytes"] == 0 for c in stock_report["components"]))
        compare_fw.check_allowlist(stock_report, {})

        # P0.3 Full candidate comparison (writes private report under build/).
        with tempfile.TemporaryDirectory(prefix="gm1-cmp-") as td:
            out_dir = Path(td)
            build_fw.build_firmware(out_dir, skip_cargo_build=True)
            cand_fw = out_dir / "GM1__V11.bin"
            priv_report = build_fw.ROOT / "build" / "stock_vs_candidate_report.json"
            rep = compare_fw.compare_stock_to_candidate(
                build_fw.OFFICIAL_FW, cand_fw, out_report=priv_report, verify_signature=True
            )
            self.assertTrue(priv_report.is_file())
            self.assertTrue(rep["official_signature_verified"])
            self.assertTrue(rep["all_components_independently_decrypted"])
            self.assertEqual(rep["omitted_components"], ["other", "eep"])
            prog = next(c for c in rep["components"] if c["name"] == "program")
            self.assertEqual(prog["omitted_tail"]["bytes"], 0x80000)
            self.assertTrue(prog["omitted_tail"]["official_tail_all_ff"])

            # P1.5 Minimal single-change ARM-only container (separates LUT recipe from ARM cave).
            off_raw = build_fw.OFFICIAL_FW.read_bytes()
            off_dir = build_fw.parse_official_directory(off_raw)
            arm_orig = (build_fw.DECODED_DIR / "03_armcode.decoded.bin").read_bytes()
            arm_one = bytearray(arm_orig)
            arm_one[0x002D2000:0x002D2004] = b"STR1"
            arm_one_b = bytes(arm_one)

            # Repack all 6 official components untouched except the 4-byte ARM sentinel.
            minimal_plains = {
                "program": (build_fw.DECODED_DIR / "00_program.decoded.bin").read_bytes(),
                "guires": (build_fw.DECODED_DIR / "01_guires.decoded.bin").read_bytes(),
                "program2": (build_fw.DECODED_DIR / "02_program2.decoded.bin").read_bytes(),
                "armcode": arm_one_b,
                "other": (build_fw.DECODED_DIR / "04_other.decoded.bin").read_bytes(),
                "eep": (build_fw.DECODED_DIR / "05_eep.decoded.bin").read_bytes(),
            }
            raw_min = bytearray(off_raw[: build_fw.PAYLOAD_START])
            raw_min[0x200] = 0
            raw_min[0x220:0x260] = bytes(64)
            struct.pack_into("<I", raw_min, 0x2E8, 6)
            raw_min[build_fw.TABLE_OFFSET : build_fw.PAYLOAD_START] = bytes(
                build_fw.PAYLOAD_START - build_fw.TABLE_OFFSET
            )
            for idx, (name, plain) in enumerate(minimal_plains.items()):
                e = off_dir[name]
                enc = build_fw.encrypt_component(plain, e["field16_hex"], out_dir, f"min_{name}")
                struct.pack_into(
                    "<12s4I32s16s16s",
                    raw_min,
                    build_fw.TABLE_OFFSET + idx * build_fw.ENTRY_SIZE,
                    name.encode("ascii"),
                    len(raw_min) - 0x200,
                    len(plain),
                    e["destination_offset_candidate"],
                    3,
                    bytes.fromhex(build_fw.sha256_hex(plain)),
                    bytes.fromhex(e["field16_hex"]),
                    bytes.fromhex(e["reserved16_hex"]),
                )
                raw_min.extend(enc)
            struct.pack_into("<I", raw_min, 0x3C, len(raw_min) - 0x200)
            raw_min[0x2A0:0x2E0] = raw_min[:0x40]
            struct.pack_into("<I", raw_min, 0x40, zlib.crc32(raw_min[0x200:]) & 0xFFFFFFFF)
            min_fw = out_dir / "GM1__V11.minimal.bin"
            min_fw.write_bytes(bytes(raw_min))

            min_rep = compare_fw.compare_stock_to_candidate(
                build_fw.OFFICIAL_FW, min_fw, verify_signature=False
            )
            self.assertEqual(min_rep["omitted_components"], [])
            # Passes exact 4-byte allowlist, rejects tighter 3-byte allowlist.
            compare_fw.check_allowlist(min_rep, {"armcode": [(0x002D2000, 0x002D2004)]})
            with self.assertRaisesRegex(ValueError, "outside allowlist"):
                compare_fw.check_allowlist(min_rep, {"armcode": [(0x002D2000, 0x002D2003)]})

    def test_stage4a_mn103_loader_opcodes_and_storm1_cfg_crc32(self) -> None:
        import make_storm1_cfg  # type: ignore
        import mn103_bridge  # type: ignore

        # 1. Verify Stage 4a MN103 SD config loader fits cleanly after Stage 3b and contains
        #    exact verified call targets, frame sizes, register masks, and string literals.
        stub3b = mn103_bridge.encode_mn103_stage3b_photo_style_bridge()
        self.assertLessEqual(
            len(stub3b),
            mn103_bridge.MN103_STAGE4A_LOADER_ADDR - mn103_bridge.MN103_BRIDGE_ADDR,
        )
        base = mn103_bridge.MN103_STAGE4A_LOADER_ADDR
        loader = mn103_bridge.encode_mn103_stage4a_sd_config_loader(base)
        self.assertLessEqual(len(loader), mn103_bridge.MN103_STAGE4A_LOADER_MAX)
        self.assertIn(b"A:\\STORM1.CFG\x00", loader)
        self.assertIn(b"rb\x00", loader)

        # Decode every 7-byte `call rel32, [regs], frame` (0xDD) and verify exact GM1 targets & ABIs.
        calls: dict[int, tuple[int, int]] = {}
        for i in range(len(loader) - 7):
            if loader[i] == 0xDD:
                rel, mask, frame = struct.unpack_from("<iBB", loader, i + 1)
                target = (base + i + rel) & 0xFFFFFFFF
                if target in (
                    mn103_bridge.MN103_NATIVE_TASK9_RECEIVE,
                    mn103_bridge.MN103_NATIVE_FILE_OPEN,
                    mn103_bridge.MN103_NATIVE_FILE_SIZE,
                    mn103_bridge.MN103_NATIVE_FILE_READ,
                    mn103_bridge.MN103_NATIVE_FILE_CLOSE,
                    mn103_bridge.MN103_IPC_SEND,
                ):
                    calls[target] = (mask, frame)
        self.assertEqual(
            calls,
            {
                mn103_bridge.MN103_NATIVE_TASK9_RECEIVE: (0xA0, 16),
                mn103_bridge.MN103_NATIVE_FILE_OPEN: (0xC0, 32),
                mn103_bridge.MN103_NATIVE_FILE_SIZE: (0x00, 8),
                mn103_bridge.MN103_NATIVE_FILE_READ: (0x20, 20),
                mn103_bridge.MN103_NATIVE_FILE_CLOSE: (0x80, 8),
                mn103_bridge.MN103_IPC_SEND: (0xF0, 24),
            },
        )
        # Verify entry `jmp 0x402458D7` immediately after `movm (sp), [...]` (offset 56).
        self.assertEqual(loader[56], 0xDC)
        jmp_rel = struct.unpack_from("<i", loader, 57)[0]
        self.assertEqual((base + 56 + jmp_rel) & 0xFFFFFFFF, mn103_bridge.MN103_TASK9_RECEIVE_RETURN)

        # 2. Verify make_storm1_cfg produces valid 512B STM1 sector with IEEE CRC32.
        cfg = make_storm1_cfg.encode_storm1_cfg(
            [
                make_storm1_cfg.SlotSpec(lut_index=10, contrast=12),
                make_storm1_cfg.SlotSpec(lut_index=9),
                make_storm1_cfg.SlotSpec(lut_index=14),
                make_storm1_cfg.SlotSpec(lut_index=7),
                make_storm1_cfg.SlotSpec(lut_index=5),
            ],
            active_slot=2,
        )
        self.assertEqual(len(cfg), 512)
        self.assertEqual(cfg[:5], b"STM1\x01")
        self.assertEqual(cfg[5], 2)
        self.assertEqual(
            struct.unpack_from("<I", cfg, 508)[0],
            zlib.crc32(cfg[:508]) & 0xFFFFFFFF,
        )


if __name__ == "__main__":
    unittest.main()
