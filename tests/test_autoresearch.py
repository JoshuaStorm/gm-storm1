"""No model, network, repo writes or firmware inputs required."""

import json
import time
import unittest
from unittest.mock import Mock, patch

from tools.autoresearch import splash

VALID = "fn example() {}"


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


class Splash(unittest.TestCase):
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

    def test_request_and_response(self):
        body = splash.request_body("test", 12288, 24576, 900)
        self.assertEqual(body["priority"], "background")
        self.assertEqual(body["reasoning_effort"], "high")
        self.assertEqual(
            (
                body["temperature"],
                body["top_p"],
                body["top_k"],
                body["presence_penalty"],
                body["repetition_penalty"],
            ),
            (0.7, 0.95, 20, 0.4, 1.05),
        )
        with patch.object(splash.http.client, "HTTPConnection") as client:
            reply = client.return_value.getresponse.return_value
            reply.status = 200
            reply.__iter__.return_value = toy_stream(VALID)
            self.assertEqual(splash.request(8000, 10, body), (VALID, 13))
            client.return_value.close.assert_called_once()
