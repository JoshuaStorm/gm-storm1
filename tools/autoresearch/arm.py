"""Frozen ARM release builds for candidate-only experiments. Never install an image."""

import json
import math
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# name -> (gm1-lut source, function, benchmark group, local context)
TARGETS = {
    "halation": (
        "halation",
        "iir_exp_vert_const",
        "halation",
        "FIELD_W=180, FIELD_H=120. Preserve both directions and signed shift rounding.",
    ),
    "glitch": (
        "glitch",
        "glitch_pin_matrix_yuyv",
        "glitch",
        "Packed YUYV, even w. Preserve the PRNG, salt, layer order and wrapping arithmetic.",
    ),
    "grain": (
        "grain",
        "blur_tile_pass",
        "grain",
        "Separable toroidal tile blur. Preserve tmp and dst, including intermediate rounding.",
    ),
    "mode33": (
        "pipeline",
        "select_tetrahedron_33_packed",
        "mode33",
        "Q12 RGB <=4095. Preserve packed byte strides, weights, and R > G > B ties. Keep the proved arithmetic.",
    ),
    "rebake": (
        "pipeline",
        "invert_monotonic_curve_q16",
        "rebake",
        "SHAPER_LEN=256, Q12_ONE=4096. Preserve plateau selection, boundaries and exact integer rounding.",
    ),
    "tetra": (
        "pipeline",
        "tetrahedral_sample_q12_17_interior",
        "lut",
        "17 cubed LUT, red fastest. Preserve Q12 rounding, simplex ordering and ties.",
    ),
    "yuv": (
        "pipeline",
        "apply_mode_b17_yuyv",
        "lut",
        "Preserve tail handling, Q12 saturation and rounded pairwise U/V averages.",
    ),
    "diffusion": (
        "diffusion",
        "iir_2d",
        "diffusion",
        "FW=180 FH=120. Keep the two horizontal and two vertical passes in order.",
    ),
}


def source(task):
    return Path("crates/gm1-lut/src") / (TARGETS[task][0] + ".rs")


def function(task, text):
    name = TARGETS[task][1]
    start = re.search(rf"^(?:pub )?fn {name}\b", text, re.MULTILINE)
    if start is None:
        raise ValueError(f"cannot locate {name}")
    return text[start.start() : text.index("\n}", start.end()) + 2]


def validate(original, code):
    header = original.split("{", 1)[0].rstrip()
    body = code[len(header) :].strip()
    if (
        not code.startswith(header)
        or not body.startswith("{")
        or not body.endswith("}")
    ):
        raise ValueError("keep the exact function header and one body")
    # Only safe scalar Rust. No item injection, macro expansion, attributes or literals
    # that could hide a closing brace. Candidate code is never built for the host.
    if not body.isascii() or re.search(
        r"""[#"'`$]|/\*|//|\b(?:fn|mod|unsafe|extern|static|use|impl|trait|asm|include|std|alloc|crate|super)\b|\w+\s*!(?!=)""",
        body,
    ):
        raise ValueError(
            "use safe Rust without comments, macros, imports or nested items"
        )
    depth = 0
    for char in body[:-1]:
        depth += (char == "{") - (char == "}")
        if depth < 1:
            raise ValueError("multiple items")
    if depth != 1:
        raise ValueError("unbalanced braces")


PAYLOAD_LIMIT = 365_000
PERF_PAYLOAD_GROWTH = 2048


def compare(name, reference, result, max_payload_growth=0):
    limit = min(PAYLOAD_LIMIT, reference["payload_bytes"] + max_payload_growth)
    if not 0 < result["payload_bytes"] <= limit:
        raise ValueError(
            f"payload {result['payload_bytes']} B exceeds {limit} B budget"
        )
    expected = reference["benchmarks"]
    if not expected or expected.keys() != result["benchmarks"].keys():
        raise ValueError("benchmark set changed")
    for key, base in expected.items():
        cur = result["benchmarks"][key]
        if base.keys() != cur.keys():
            raise ValueError(f"{key}: invalid or regressed benchmark")
        for k, v in base.items():
            if not math.isfinite(cur[k]) or not 0 < cur[k] <= v * 1.0005:
                raise ValueError(
                    f"{key}.{k}: regressed benchmark ({v} -> {cur[k]})"
                )
    cases = result["cases"]
    if cases.keys() != reference["cases"].keys():
        raise ValueError("workload set changed")
    total = 0
    for key, base in reference["cases"].items():
        cur = cases[key]
        if any(
            cur[field] != base[field] for field in ("rc", "sha256", "pixels", "group")
        ):
            raise ValueError(f"{key}: ARM output or status changed")
        if not 0 < cur["insns"] <= base["insns"]:
            raise ValueError(
                f"{key}: ARM instructions {base['insns']} -> {cur['insns']}"
            )
        if cur["group"] == TARGETS[name][2]:
            total += cur["insns"]
    if not total:
        raise ValueError("no matching workload")
    return total


class Session:
    def __init__(self, work, revision, deadline):
        self.work = work.resolve()
        self.deadline = deadline
        with tempfile.TemporaryFile() as archive:
            subprocess.run(
                [
                    "git",
                    "archive",
                    revision,
                    "Cargo.toml",
                    "Cargo.lock",
                    "memory.x",
                    ".cargo",
                    "crates",
                    "tools",
                ],
                cwd=ROOT,
                stdout=archive,
                check=True,
            )
            archive.seek(0)
            subprocess.run(["tar", "-xf", "-"], cwd=work, stdin=archive, check=True)
        self.baseline = self.build()

    def task(self, name):
        original = function(name, (self.work / source(name)).read_text())
        return (name, original.split("{", 1)[0].strip(), TARGETS[name][3], original)

    def build(self):
        left = self.deadline - time.monotonic()
        if left <= 0:
            raise TimeoutError("ARM run deadline")
        env = {
            **os.environ,
            "CARGO_NET_OFFLINE": "true",
            "CARGO_TARGET_DIR": str(self.work / "target"),
            "CARGO_BUILD_JOBS": "2",
        }
        with subprocess.Popen(
            [sys.executable, "-I", str(Path(__file__).with_name("arm_worker.py"))],
            cwd=self.work,
            env=env,
            start_new_session=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        ) as proc:
            try:
                out, err = proc.communicate(timeout=min(left, 180))
            finally:
                if proc.poll() is None:
                    os.killpg(proc.pid, signal.SIGKILL)
            if proc.returncode:
                message = err.replace(str(self.work), ".").strip()
                if "UC_ERR_INSN_INVALID" in message:
                    raise ValueError(
                        "UC_ERR_INSN_INVALID (likely Rust panic/OOB trap `udf` — check slice bounds and shifts)"
                    )
                if message.startswith("Traceback"):
                    message = message.splitlines()[-1]
                else:
                    idx = message.find("error")
                    if idx >= 0:
                        message = message[idx : idx + 1400]
                raise ValueError(message[-1400:] or "ARM worker failed")
        return json.loads(out)

    def measure(self, task, code):
        name, _, _, original = task
        if code == original:
            return self.baseline
        validate(original, code)
        path = self.work / source(name)
        text = path.read_text()
        if text.count(original) != 1:
            raise ValueError("ambiguous ARM target")
        try:
            path.write_text(text.replace(original, code))
            result = self.build()
        finally:
            path.write_text(text)
        compare(
            name,
            self.baseline,
            result,
            max_payload_growth=getattr(self, "max_payload_growth", 0),
        )
        return result
