import json
import re
import subprocess
import unittest
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import audit_arm_stack  # noqa: E402
import firmware_report  # noqa: E402


class TestArmStackBudget(unittest.TestCase):
    def test_all_c_abi_entries_within_rtos_stack_budget(self) -> None:
        elf = audit_arm_stack.build_unstripped_elf(ROOT / "build" / "stack_audit_target")
        sections = subprocess.check_output([audit_arm_stack.find_llvm_objdump(), "-h", elf], text=True)
        bss = re.search(r"\.bss\s+([0-9a-f]+)\s+([0-9a-f]+)", sections)
        self.assertIsNotNone(bss)
        size, start = (int(value, 16) for value in bss.groups())
        self.assertEqual(start, 0x33100000)
        # Two 64,800-byte histories are now linked. Preserve the 64 KiB integration reserve.
        self.assertGreaterEqual(1024 * 1024 - size, 64 * 1024)
        report = audit_arm_stack.audit_elf(
            elf,
            max_callchain=8192,
            max_frame=4096,
        )
        resources = firmware_report.summarize(elf, report)
        self.assertEqual(len(resources["elf_sha256"]), 64)
        self.assertEqual(len(resources["payload_sha256"]), 64)
        self.assertEqual(resources["bss_linked_origin"], "0x33100000")
        self.assertEqual(resources["candidate_arm_view"], "0x33100000")
        self.assertTrue(resources["arm_mmu_cached_wbwa_verified"])
        self.assertFalse(resources["physical_memory_ownership_verified"])
        self.assertEqual(resources["bss_bytes"], size)
        self.assertGreater(resources["scratch_in_bss_bytes"], 0)
        self.assertGreaterEqual(resources["code_cave_free_bytes"], 0)
        self.assertEqual(resources["dispatch_words"]["41"], "gm1_snap_position")
        self.assertEqual(resources["dispatch_words"]["42"], "gm1_capture_to_sink")
        self.assertEqual(resources["dispatch_words"]["43"], "gm1_video_hook")
        self.assertEqual(resources["dispatch_words"]["44"], "gm1_ipc_dispatch")
        self.assertEqual(resources["dispatch_words"]["45"], "gm1_ipc_native_callback")
        (ROOT / "build/firmware-report.json").write_text(json.dumps(resources, indent=2) + "\n")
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
