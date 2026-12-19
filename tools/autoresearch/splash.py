"""Bounded single-turn Splash requests. Discard reasoning as it streams."""

import http.client
import json
import signal
import time
from contextlib import contextmanager

MODEL = "mlx-community/Qwen4-35B-A3B-4bit"
IDLE = 90


def request_body(prompt, thinking, tokens, timeout, model=None, effort="high"):
    return {
        "model": model or MODEL,
        "messages": [{"role": "user", "content": prompt}],
        "reasoning_effort": effort,
        "thinking_token_budget": thinking,
        "max_tokens": tokens,
        "temperature": 0.7,
        "top_p": 0.95,
        "top_k": 20,
        "min_p": 0.0,
        "presence_penalty": 0.4,
        "frequency_penalty": 0.0,
        "priority": "background",
        "repetition_penalty": 1.05,
        "timeout": timeout,
        "stream": True,
        "stream_options": {"include_usage": True},
    }


@contextmanager
def watchdog(seconds):
    """Bound even a socket that keeps sending partial lines or heartbeats."""
    end = time.monotonic() + seconds

    def expire(*_):
        raise TimeoutError("request deadline or stalled generation")

    def refresh():
        left = end - time.monotonic()
        if left <= 0:
            expire()
        signal.setitimer(signal.ITIMER_REAL, min(IDLE, left))

    previous = signal.signal(signal.SIGALRM, expire)
    try:
        refresh()
        yield refresh
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)


def read_events(lines, refresh):
    answer = []
    tail = ""
    finish = None
    tokens = None
    size = 0
    for line in lines:
        if not line.startswith(b"data:"):
            continue
        raw = line[5:].strip()
        if raw == b"[DONE]":
            break
        event = json.loads(raw)
        if "error" in event:
            raise ValueError("Splash stream error")
        if event.get("usage"):
            tokens = event["usage"].get("completion_tokens")
        for choice in event.get("choices", []):
            finish = choice.get("finish_reason") or finish
            delta = choice.get("delta", {})
            for key in ("reasoning_content", "content"):
                chunk = delta.get(key)
                if not chunk:
                    continue
                refresh()
                size += len(chunk)
                if size > 1_000_000:
                    raise ValueError("oversize generation")
                # A recurring long suffix also catches cycles split across SSE chunks.
                tail = (tail + chunk)[-8192:]
                if len(tail) >= 512 and tail.count(tail[-160:]) >= 4:
                    raise ValueError("repeated generation")
                if key == "content":
                    answer.append(chunk)
    if finish != "stop" or not answer:
        raise ValueError("empty or incomplete generation")
    return "".join(answer), tokens


def request(port, seconds, body=None, model=None):
    target_model = model or MODEL
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=IDLE)
    try:
        with watchdog(seconds) as refresh:
            if body is None:
                conn.request("GET", "/v1/models")
            else:
                conn.request(
                    "POST",
                    "/v1/chat/completions",
                    json.dumps(body),
                    {"Content-Type": "application/json"},
                )
            response = conn.getresponse()
            if response.status != 200:
                raise ValueError(f"Splash HTTP {response.status}")
            if body is None:
                models = json.load(response)["data"]
                return next((m for m in models if m["id"] == target_model), None)
            return read_events(response, refresh)
    finally:
        conn.close()
