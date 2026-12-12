import unittest
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import coverage_report  # noqa: E402


class TestVerificationCoverageMap(unittest.TestCase):
    def test_no_unclassified_asm_and_all_anneal_roots_exist(self) -> None:
        m = coverage_report.run_layer3_formal_matrix()
        self.assertTrue(m["neon_abi_ok"], f"NEON ABI violations: {m['neon_abi_violations']}")
        self.assertEqual(
            m["unclassified_asm"],
            [],
            f"Found unclassified asm! blocks: {m['unclassified_asm']}",
        )
        self.assertEqual(
            m["anneal_unmatched_roots"],
            [],
            f"Anneal request.json roots not found in source: {m['anneal_unmatched_roots']}",
        )
        self.assertGreaterEqual(len(m["anneal_v1_roots"]), 14)
        self.assertGreaterEqual(len(m["anneal_v2_roots"]), 1)
        self.assertGreaterEqual(m["lean_theorem_count"], 13)


if __name__ == "__main__":
    unittest.main()
