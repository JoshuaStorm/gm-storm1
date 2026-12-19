"""Offline ARM acceptance, recovery and isolation tests. No live generation."""

import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from tools.autoresearch import __main__ as runner
from tools.autoresearch import arm


def report(count):
    return {
        "payload_bytes": 350000,
        "benchmarks": {"hud": {"ms_cons": 4.91}},
        "stack_bytes": 6000,
        "cases": {
            "pin": {
                "group": "glitch",
                "pixels": 100,
                "insns": count,
                "sha256": "expected",
                "rc": 0,
            },
            "other": {
                "group": "grain",
                "pixels": 30,
                "insns": 600,
                "sha256": "unchanged",
                "rc": 0,
            },
        },
    }


class ArmRunner(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.session = arm.Session.__new__(arm.Session)
        self.session.work = self.root
        self.session.baseline = report(1000)
        self.session.deadline = time.monotonic() + 60
        self.path = self.root / arm.source("glitch")
        self.path.parent.mkdir(parents=True)
        self.path.write_text((arm.ROOT / arm.source("glitch")).read_text())
        self.task = self.session.task("glitch")

    def test_revision_function_boundaries(self):
        for name in arm.TARGETS:
            code = arm.function(name, (arm.ROOT / arm.source(name)).read_text())
            arm.validate(code, arm.re.sub(r"//.*", "", code))
            for invalid in (
                "{} fn injected() {}",
                "{unsafe {}}",
                "{include!(path)}",
                "{loop {} } }",
            ):
                with self.assertRaises(ValueError):
                    arm.validate(code, code.split("{", 1)[0] + invalid)

    def test_reject_partial_or_regressed_measurements(self):
        for field, value in [
            ("insns", 601),
            ("sha256", "different"),
            ("rc", 1),
            ("pixels", 32),
            ("insns", 0),
        ]:
            result = report(50)
            result["cases"]["other"][field] = value
            with self.assertRaises(ValueError):
                arm.compare("glitch", report(1000), result)
        partial = report(22)
        del partial["cases"]["other"]
        with self.assertRaises(ValueError):
            arm.compare("glitch", report(1000), partial)

    def test_restore_after_failure_and_restart(self):
        initial = self.path.read_bytes()
        sig = self.task[1]
        snippets = [sig + " { let v = " + str(i) + "; }" for i in range(4)]
        generate = Mock(side_effect=[(code, 3) for code in snippets])
        # Timeout, improvement, slower than saved winner, then a tie.
        self.session.build = Mock(
            side_effect=[
                subprocess.TimeoutExpired("worker", 180),
                report(998),
                report(999),
                report(998),
            ]
        )
        runner.experiment(
            self.task,
            self.root,
            self.session.deadline,
            4,
            generate,
            self.session.measure,
        )
        self.assertEqual(self.path.read_bytes(), initial)
        log = list(runner.history(self.root / "glitch.jsonl"))
        self.assertEqual(
            [r["status"] for r in log], ["failed", "saved", "failed", "no gain"]
        )
        self.assertEqual((self.root / "glitch.rs").read_text().strip(), snippets[1])
        self.session.build = Mock(return_value=report(998))
        with (self.root / "glitch.jsonl").open("ab") as f:
            f.write(b'{"partial":"\xc2')
        repeated = Mock(return_value=(snippets[1], 2))
        self.assertEqual(
            runner.experiment(
                self.task,
                self.root,
                self.session.deadline,
                24,
                repeated,
                self.session.measure,
            ),
            998,
        )
        self.session.build.assert_called_once()
        self.assertEqual(repeated.call_count, 2)
        self.assertIn(snippets[1], repeated.call_args.args[0])
        self.assertIn("duplicate", repeated.call_args.args[0])
        self.assertEqual(len(list(runner.history(self.root / "glitch.jsonl"))), 6)
        self.assertTrue((self.root / "glitch.partial").exists())
        self.assertEqual(initial, self.path.read_bytes())

    def test_stalled_generation_stops(self):
        generate = Mock(side_effect=TimeoutError("stall"))
        with patch.object(runner, "sleep"):
            runner.experiment(
                self.task,
                self.root,
                self.session.deadline,
                24,
                generate,
                self.session.measure,
            )
        self.assertEqual(generate.call_count, 5)

    def test_default_offline_and_task_selection(self):
        with (
            patch.object(arm, "ROOT", self.root),
            patch.object(runner.subprocess, "check_output", return_value="revision"),
            patch.object(arm, "Session", return_value=self.session),
            patch.object(self.session, "task", return_value=self.task),
            patch.object(runner.splash, "request") as inference,
            patch("sys.argv", ["runner", "--task", "glitch"]),
        ):
            runner.main()
            inference.assert_not_called()

    def test_worker_deadline(self):
        self.session.deadline = time.monotonic() + 0.1
        with patch.object(arm, "__file__", str(self.root / "arm.py")):
            (self.root / "arm_worker.py").write_text("import time\ntime.sleep(30)")
            with self.assertRaises(subprocess.TimeoutExpired):
                self.session.build()

    def test_selected_arm_task_with_simulated_responses(self):
        code = self.task[1] + " { let v = 1; }"
        model = {"reasoning": {"efforts": ["high"]}, "context_length": 65536}
        with (
            patch.object(arm, "ROOT", self.root),
            patch.object(runner.subprocess, "check_output", return_value="revision"),
            patch.object(arm, "Session", return_value=self.session),
            patch.object(
                self.session,
                "task",
                side_effect=lambda key: self.task if key == "glitch" else (key,),
            ),
            patch.object(self.session, "build", return_value=report(998)) as build,
            patch.object(
                runner.splash,
                "request",
                side_effect=[model, (code, 3), (code, 3), (code, 3)],
            ),
            patch("sys.argv", ["runner", "--run", "--task", "glitch"]),
        ):
            runner.main()
        build.assert_called_once()
        (folder,) = (self.root / "build/autoresearch").glob("metrics-*")
        self.assertEqual((folder / "glitch.rs").read_text().strip(), code)
        self.assertTrue((folder / "baseline.json").exists())

    def test_compare_rejects_payload_growth_and_benchmark_regression(self):
        base = report(1000)
        bigger = report(990)
        bigger["payload_bytes"] = base["payload_bytes"] + 4
        with self.assertRaises(ValueError):
            arm.compare("glitch", base, bigger)
        self.assertEqual(
            arm.compare(
                "glitch", base, bigger, max_payload_growth=arm.PERF_PAYLOAD_GROWTH
            ),
            990,
        )
        over_cap = report(990)
        over_cap["payload_bytes"] = arm.PAYLOAD_LIMIT + 4
        with self.assertRaises(ValueError):
            arm.compare(
                "glitch", base, over_cap, max_payload_growth=arm.PERF_PAYLOAD_GROWTH * 10
            )

        slower = report(990)
        slower["benchmarks"]["hud"]["ms_cons"] = 4.92
        with self.assertRaises(ValueError):
            arm.compare("glitch", base, slower)

    def test_metrics_review_prompts_and_gains(self):
        from tools.autoresearch import metrics

        rev = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=arm.ROOT, text=True
        ).strip()
        for group in ("performance", "workflows", "host-coverage", "arm-coverage", "formal", "ci"):
            prompt = metrics.review_prompt(group, rev, "")
            self.assertIn(group, prompt)
            self.assertIn(metrics.GROUPS[group], prompt)

        before = report(1000)
        after = report(990)
        after["payload_bytes"] = before["payload_bytes"] - 16
        self.assertEqual(
            set(metrics.gains("glitch", before, after, fewer_instructions=True)),
            {"payload", "performance"},
        )
