import unittest
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import audit_arm_stack  # noqa: E402


class TestArmStackBudget(unittest.TestCase):
    def test_all_c_abi_entries_within_rtos_stack_budget(self) -> None:
        elf = audit_arm_stack.build_unstripped_elf(ROOT / "build" / "stack_audit_target")
        report = audit_arm_stack.audit_elf(
            elf,
            max_callchain=8192,
            max_frame=4096,
        )
        self.assertGreater(report["function_count"], 20)
        self.assertIn("gm1_apply_grain_yuyv", report["entries"])
        self.assertIn("gm1_benchmark_slider_rebake", report["entries"])
        self.assertIn("gm1_render_osd_frame", report["entries"])
        self.assertEqual(
            report["violations"],
            [],
            f"ARMv7-A stack budget exceeded:\n" + "\n".join(report["violations"]),
        )


if __name__ == "__main__":
    unittest.main()
