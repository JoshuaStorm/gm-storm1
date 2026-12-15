"""Offline checks for DMC-GM1 captures and physical measurement logs."""
from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path
import statistics
import subprocess
import sys


def verify_component(verifier: Path, capture: Path, secondary: bool, digest: str) -> dict:
    """Require a complete, packet-verified acquisition from the vendor reader."""
    result = subprocess.run(
        [sys.executable, str(verifier), str(capture)], check=True, capture_output=True, text=True
    )
    report = json.loads(result.stdout)
    modes = ("secondary", "resume-secondary") if secondary else ("program", "resume")
    base, size = (0x41400000, 0x360000) if secondary else (0x40000000, 0x900000)
    if (report["model"] != "DMC-GM1" or report["mode"] not in modes
            or report["complete"] is not True or report["errors"]
            or int(report["program_file_base"], 16) != base
            or report["verified_prefix_bytes"] != size or report["program_sha256"] != digest):
        raise ValueError(f"Unexpected or incomplete GM1 capture: {capture}")
    return report


def stats(values: list[float]) -> dict:
    ordered = sorted(values)
    return {"count": len(values), "median": statistics.median(ordered),
            "p95": ordered[math.ceil(0.95 * len(values)) - 1], "max": ordered[-1]}


def measurements(path: Path) -> dict:
    raw = path.read_bytes()
    run = json.loads(raw)
    if run["model"] != "DMC-GM1" or not run["setup"].strip():
        raise ValueError("Camera model and physical setup are required")
    fw = run["firmware_sha256"]
    if len(fw) != 64 or any(c not in "0123456789abcdef" for c in fw):
        raise ValueError("Expected lowercase firmware SHA-256")
    frames = run["presented_us"]
    shots = run["shots_us"]
    if len(frames) < 2 or not shots:
        raise ValueError("Need consecutive presentation times and shutter/ready pairs")
    def timestamp(t):
        return type(t) is int and 0 <= t < 2**63
    if not all(timestamp(t) for t in frames) or any(b <= a for a, b in zip(frames, frames[1:])):
        raise ValueError("Non-monotonic presentation times")
    if any(not timestamp(a) or not timestamp(b) or b <= a for a, b in shots):
        raise ValueError("Invalid shutter/ready timestamps")
    patches = run["patches_lab"]
    if len(patches) != 24:
        raise ValueError("Expected all 24 chart patches")
    def valid_lab(lab):
        return (len(lab) == 3 and all(type(x) in (int, float) and math.isfinite(x)
                and abs(x) <= 200 for x in lab) and 0 <= lab[0] <= 100)
    if any(not valid_lab(a) or not valid_lab(b) for a, b in patches):
        raise ValueError("Invalid CIELAB readings")
    errors = [math.dist(a, b) for a, b in patches]
    return {
        "setup": run["setup"], "firmware_sha256": fw,
        "input_sha256": hashlib.sha256(raw).hexdigest(),
        "presented_fps": (len(frames) - 1) * 1e6 / (frames[-1] - frames[0]),
        "frame_interval_ms": stats([(b-a)/1000 for a, b in zip(frames, frames[1:])]),
        "shutter_to_ready_ms": stats([(b-a)/1000 for a, b in shots]),
        "delta_e_76": dict(stats(errors), mean=statistics.mean(errors), per_patch=errors),
    }
