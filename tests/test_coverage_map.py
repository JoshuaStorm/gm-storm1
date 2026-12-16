import unittest
import json
from unittest.mock import patch
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import coverage_report  # noqa: E402
import verification  # noqa: E402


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
        self.assertEqual(len(m["targets"]), len(m["anneal_v1_roots"]) + len(m["anneal_v2_roots"]))
        pipeline = [r for r in m["asm_blocks"] if r["file"].endswith("/pipeline.rs")]
        self.assertGreaterEqual(len(pipeline), 6)
        self.assertIn("clamp_q12", {r["fn"] for r in pipeline})
        self.assertGreaterEqual(len(m["anneal_v1_roots"]), 23)
        self.assertGreaterEqual(len(m["anneal_v2_roots"]), 1)
        self.assertGreaterEqual(m["lean_theorem_count"], 13)

    def test_arm_floor_and_individual_exports(self):
        entries = {fn: {"executed": 1} for fn in coverage_report.EXPECTED_ARM_EXPORTS}
        layer = dict(gm1_total_insns=1001, gm1_executed_insns=701, per_function=entries)
        self.assertEqual(coverage_report.arm_regressions(layer), [])
        layer["gm1_executed_insns"] = 700
        self.assertTrue(coverage_report.arm_regressions(layer))
        layer["gm1_executed_insns"] = 990
        entries["gm1_update_histogram_yuyv"]["executed"] = 0
        self.assertIn("gm1_update_histogram_yuyv", coverage_report.arm_regressions(layer)[0])
        entries["gm1_update_histogram_yuyv"]["executed"] = 1
        replacement = dict(entries)
        replacement.pop("gm1_tools_io")
        replacement["gm1_replacement"] = {"executed": 1}
        errors = coverage_report.arm_regressions(dict(layer, per_function=replacement))
        self.assertIn("gm1_tools_io", "\n".join(errors))
        self.assertIn("gm1_replacement", "\n".join(errors))

    def test_dispatch_table_exports_match_expected_names(self):
        import re
        text = (ROOT / "crates/gm1-firmware/src/lib.rs").read_text()
        block = re.search(r"pub static GM1_DISPATCH: DispatchTable = DispatchTable \{(.*?)\};", text, re.S)
        self.assertIsNotNone(block)
        names = set(re.findall(r":\s*(gm1_[a-z0-9_]+)", block.group(1)))
        self.assertEqual(names, set(coverage_report.EXPECTED_ARM_EXPORTS))

    def test_assembly_changes_require_review(self):
        files = verification.inventory()
        row = next(r for r in files["crates/gm1-lut/src/pipeline.rs"] if r["kind"] == "asm")
        row["tokens"] += ' "nop"'
        with patch.object(verification, "inventory", return_value=files):
            self.assertEqual(len(coverage_report.run_layer3_formal_matrix()["unclassified_asm"]), 1)

    def test_receipt_source_and_scope_must_match(self):
        path, req, source = next(verification.requests())
        comp = req["compilation"]
        pin = json.loads((ROOT / "formal/anneal/requests.json").read_text())[path.parent.name]
        roots = sorted(req["scope"]["roots"])
        receipt = dict(schema_version=3, status="selected_unit_verified", taint_reasons=[],
                       request_sha256=pin["normalized_request"], configuration=comp,
                       scope=dict(req["scope"], roots=roots), selected=[dict(path=r) for r in roots],
                       sources=[dict(relative_path=source.name, sha256=verification.digest(source))],
                       audit=dict(sorryDeclarations=[], kernelsPassed=["fixture"], sources=[
                           dict(item, sourceSha256=verification.digest(path.parent / item["path"]))
                           for item in req["proof"]["sources"]]))
        verification.validate_receipt(path, req, receipt)
        for field, bad in [("sources", []), ("selected", []), ("request_sha256", "bad"),
                           ("taint_reasons", ["unsafe"]), ("audit", dict(receipt["audit"],sources=[]))]:
            with self.assertRaises(ValueError):
                verification.validate_receipt(path, req, dict(receipt, **{field:bad}))


if __name__ == "__main__":
    unittest.main()
