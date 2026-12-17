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
    if any(b > c for (_, b), (c, _) in zip(shots, shots[1:])):
        raise ValueError("Overlapping or unordered shutter/ready intervals")
    phases = {}
    if "completed_us" in run:
        checkpoints = run["completed_us"]
        if not isinstance(checkpoints, list) or len(checkpoints) != len(shots):
            raise ValueError("Expected one processing, JPEG and card completion triple per shot")
        timings = [[], [], [], []]
        for (start, ready), row in zip(shots, checkpoints):
            if not isinstance(row, list) or len(row) != 3 or not all(map(timestamp, row)):
                raise ValueError("Invalid completion timestamps")
            edges = [start, *row, ready]
            if edges != sorted(edges):
                raise ValueError("Overlapping or out-of-order shot phases")
            for values, a, b in zip(timings, edges, edges[1:]):
                values.append((b - a) / 1000)
        phases = dict(zip(("shutter_to_processed", "jpeg", "card", "remaining"), map(stats, timings)))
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
        "duration_us": frames[-1] - frames[0], "setup_id": run.get("setup_id"),
        "presented_fps": (len(frames) - 1) * 1e6 / (frames[-1] - frames[0]),
        "frame_interval_ms": stats([(b-a)/1000 for a, b in zip(frames, frames[1:])]),
        "shutter_to_ready_ms": stats([(b-a)/1000 for a, b in shots]),
        "serial_phases_ms": phases,
        "delta_e_76": dict(stats(errors), mean=statistics.mean(errors), per_patch=errors),
    }


def compare_runs(stock: Path, candidate: Path) -> dict:
    """Compare matched measurements without treating user logs as device proof."""
    reports = []
    for path, role in [(stock, "stock"), (candidate, "candidate")]:
        result = measurements(path)
        if result["duration_us"] < 30_000_000 or result["shutter_to_ready_ms"]["count"] < 30:
            raise ValueError(f"{role} requires 30 seconds of presentation and 30 shots")
        if not isinstance(result["setup_id"], str) or not result["setup_id"].strip():
            raise ValueError(f"{role} requires a matched setup_id")
        reports.append(result)
    before, after = reports
    if before["setup_id"] != after["setup_id"]:
        raise ValueError("Different setup_id values")
    if before["input_sha256"] == after["input_sha256"]:
        raise ValueError("Duplicate measurement logs")
    return {
        "stock": before,
        "candidate": after,
        "p95_serial_phase_delta_ms": {
            name: after["serial_phases_ms"][name]["p95"] - before["serial_phases_ms"][name]["p95"]
            for name in sorted(before["serial_phases_ms"].keys() & after["serial_phases_ms"].keys())
        },
        "candidate_minus_stock": {
            "presented_fps": after["presented_fps"] - before["presented_fps"],
            "p95_frame_ms": after["frame_interval_ms"]["p95"] - before["frame_interval_ms"]["p95"],
            "p95_ready_ms": after["shutter_to_ready_ms"]["p95"] - before["shutter_to_ready_ms"]["p95"],
            "mean_delta_e_76": after["delta_e_76"]["mean"] - before["delta_e_76"]["mean"],
        },
    }
