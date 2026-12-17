"""Schema and sanity checks for build/gm1_v11_symbols.json."""
from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _artifacts import SKIP_REASON, firmware_artifacts_available  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
SYMBOLS_JSON = ROOT / "build" / "gm1_v11_symbols.json"


@unittest.skipUnless(firmware_artifacts_available(), SKIP_REASON)
class TestGm1Symbols(unittest.TestCase):
    def test_symbols_json_exists_and_valid(self) -> None:
        self.assertTrue(SYMBOLS_JSON.is_file(), f"Missing {SYMBOLS_JSON}")
        data = json.loads(SYMBOLS_JSON.read_text())

        self.assertIn("DMC-GM1", data["target_hardware"])
        arm_caves = data["code_caves"]["armcode_03"]
        self.assertGreaterEqual(len(arm_caves), 1)
        self.assertGreaterEqual(arm_caves[0]["aligned_bytes"], 440 * 1024)

        mn103 = data["upstream_lut_patch"]["known_mn103_symbols"]
        self.assertEqual(mn103["opacity_cache_hook"], "0x407f434a")
        self.assertEqual(mn103["opacity_cache_routine"], "0x40740000")
        self.assertEqual(mn103["pool10_arena_start"], "0x13000000")
        self.assertEqual(mn103["pool10_arena_end"], "0x13200000")

        ghidra = data["ghidra_armcode"]
        self.assertGreater(ghidra.get("function_count", 0), 1000)
        self.assertGreaterEqual(ghidra.get("decompiled_function_count", 0), 50)
        call_graph = ghidra.get("call_graph", {})
        self.assertIn("FUN_00026b1a", call_graph)
        self.assertIn("FUN_0011bcc8@0x0011bcc8", call_graph["FUN_00026b1a"]["callers"])
        self.assertIn("FUN_0001371c", call_graph)
        self.assertGreaterEqual(len(call_graph["FUN_0001371c"]["callers"]), 2)
        self.assertIn("FUN_000285b4", call_graph)  # SD/File open & data
        self.assertIn("FUN_001144ca", call_graph)  # Display mode manager
        self.assertIn("FUN_00049224", call_graph)  # IPC recv msg

        mn103_syms = data.get("mn103_research_symbols", {})
        self.assertGreaterEqual(len(mn103_syms), 25)
        self.assertEqual(mn103_syms.get("BANK_A"), "0x80880000")
        self.assertEqual(mn103_syms.get("BANK_B"), "0x808a0000")


if __name__ == "__main__":
    unittest.main()
