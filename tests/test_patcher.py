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


if __name__ == "__main__":
    unittest.main()
