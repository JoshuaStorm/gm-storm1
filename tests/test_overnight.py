"""No model, network, repo writes or firmware inputs required."""

import json
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from tools.overnight import __main__ as runner
from tools.overnight import bench, splash

CLIP = bench.TASKS[2]
VALID = (
    CLIP[1]
    + """{
    let mut counts = [0,0];
    for pixel in pixels {
        counts[0] += usize::from(pixel.contains(&0));
        counts[1] += usize::from(pixel.contains(&255));
    }
    counts
}"""
)


def event(delta, finish=None):
    return (
        b"data: "
        + json.dumps({"choices": [{"delta": delta, "finish_reason": finish}]}).encode()
        + b"\n"
    )


def toy_stream(text):
    return [
        event({"content": text}),
        event({}, "stop"),
        b'data: {"choices": [],"usage":{"completion_tokens":13}}',
        b"data: [DONE]",
    ]


class Overnight(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "clipping.jsonl"
        self.deadline = time.monotonic() + 30

    def test_stream(self):
        refresh = Mock()
        stream = [
            b": heartbeat",
            event({}),
            event({"reasoning_content": "discard"}),
        ] + toy_stream("answer")
        self.assertEqual(splash.read_events(stream, refresh), ("answer", 13))
        self.assertEqual(refresh.call_count, 2)
        with self.assertRaisesRegex(ValueError, "repeated"):
            splash.read_events([event({"reasoning_content": "a" * 64})] * 10, refresh)
        for finish in ["length", None]:
            with self.assertRaisesRegex(ValueError, "incomplete"):
                splash.read_events([event({"content": "partial"}, finish)], refresh)

    def test_watchdog(self):
        with self.assertRaises(TimeoutError), splash.watchdog(0.05):
            time.sleep(2)
        with (
            tempfile.TemporaryDirectory() as tmp,
            self.assertRaises(subprocess.TimeoutExpired),
        ):
            bench.execute(["/bin/sleep", "2"], Path(tmp), self.deadline, 0.05)

    def test_memory_and_restart(self):
        gen = Mock(return_value=(VALID, 15))
        score = Mock(return_value=100)
        runner.experiment(CLIP, self.root, self.deadline, 24, gen, score)
        self.assertEqual(gen.call_count, 3)
        score.assert_called_once()
        with self.path.open("ab") as f:
            f.write(b'{"partial":"\xc2')
        candidate = VALID.replace("counts", "total")
        gen = Mock(return_value=(candidate, 12))
        score = Mock(side_effect=[110, 108])
        runner.experiment(CLIP, self.root, self.deadline, 1, gen, score)
        self.assertIn(VALID, gen.call_args.args[0])
        self.assertIn("duplicate", gen.call_args.args[0])
        self.assertEqual((self.root / "clipping.rs").read_text().strip(), VALID)
        self.assertEqual(
            [r["status"] for r in runner.history(self.path)],
            ["saved", "duplicate", "duplicate", "no gain"],
        )

    def test_plateau(self):
        gen = Mock(side_effect=TimeoutError("stall"))
        with patch.object(runner, "sleep"):
            runner.experiment(CLIP, self.root, self.deadline, 24, gen, Mock())
        self.assertEqual(gen.call_count, 5)

    def test_request_and_response(self):
        body = splash.request_body("test", 12288, 24576, 900)
        self.assertEqual(body["priority"], "background")
        self.assertEqual(body["reasoning_effort"], "high")
        self.assertEqual(
            (body["temperature"], body["top_p"], body["top_k"]), (1, 0.95, 20)
        )
        with patch.object(splash.http.client, "HTTPConnection") as client:
            reply = client.return_value.getresponse.return_value
            reply.status = 200
            reply.__iter__.return_value = toy_stream(VALID)
            self.assertEqual(splash.request(8000, 10, body), (VALID, 13))
            client.return_value.close.assert_called_once()

    @unittest.skipUnless(Path("/usr/bin/sandbox-exec").exists(), "macOS host sandbox")
    def test_toy_compiler_recovery(self):
        rustc = subprocess.check_output(["rustup", "which", "rustc"], text=True).strip()

        def measure(task, code):
            return bench.benchmark(task, code, rustc, self.deadline)

        loop = [event({"reasoning_content": "repetitive " * 50})]
        streams = iter(
            [
                loop,
                toy_stream(CLIP[1] + "{[0,0]}"),
                toy_stream(VALID),
                toy_stream(VALID),
                toy_stream(VALID),
            ]
        )

        def fixture(_):
            return splash.read_events(next(streams), lambda: None)

        with patch.object(runner, "sleep"):
            score = runner.experiment(
                CLIP, self.root, self.deadline, 24, fixture, measure
            )
        self.assertGreater(score, 0)
        rows = list(runner.history(self.path))
        self.assertEqual(
            [r["status"] for r in rows],
            ["failed", "failed", "saved", "duplicate", "duplicate"],
        )
        self.assertNotIn("repetitive", self.path.read_text())
