"""Offline checks for DMC-GM1 captures and physical measurement logs."""
from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path
import statistics
import struct
import subprocess
import sys

# Reviewed DMC-GM1 v1.1 profiles from vendor/lumix-firmware-research
# (`gm1-reproduction.md` and `gm1-0111-updater-profile.json`).
GM1_PROFILES: dict[str, dict] = {
    "0110": {
        "profile": "gm1-official-0110",
        "revision_words": (0x0110, 0x0110),
        "guard_page_0x400_sha256": "a03443c440d607fa2f36fe706688f0a896273ee449c6f6bd197615f96e065423",
        "program_sha256": "a96fb6da618b33207db0d357ac5e2513583aaa71dd01df44bed498e63992fabe",
        "secondary_sha256": "7e8c7d96a95a505d5500fafbd076a56e95f27267708c1f02deb2606fcd304968",
    },
    "0111": {
        "profile": "gm1-factory-0111",
        "revision_words": (0x0111, 0x0111),
        "guard_page_0x400_sha256": "9b346d941aae256b0d283499ecbf57dd9e77dde48afa7fd7819349c4e9cfe04b",
        "program_sha256": "d678b9a9a225e70f1b1144564cb5c15c01340b2877c80a47e76a256ee51b7ef3",
        "secondary_sha256": "3c6c9ddd4665f102f6d6e66631f1271120ba829deb1c88bc834d774f839b1ea8",
    },
}


def _sha256_path(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _run_capture_verifier(verifier: Path, capture: Path, secondary: bool) -> dict:
    result = subprocess.run(
        [sys.executable, str(verifier), str(capture)], check=True, capture_output=True, text=True
    )
    report = json.loads(result.stdout)
    modes = ("secondary", "resume-secondary") if secondary else ("program", "resume")
    base, size = (0x41400000, 0x360000) if secondary else (0x40000000, 0x900000)
    if (report["model"] != "DMC-GM1" or report["mode"] not in modes
            or report["complete"] is not True or report["errors"]
            or int(report["program_file_base"], 16) != base
            or report["verified_prefix_bytes"] != size):
        raise ValueError(f"Unexpected or incomplete GM1 capture: {capture}")
    return report


def verify_component(verifier: Path, capture: Path, secondary: bool, digest: str) -> dict:
    """Require a complete, packet-verified acquisition from the vendor reader."""
    report = _run_capture_verifier(verifier, capture, secondary)
    if report["program_sha256"] != digest:
        raise ValueError(f"Unexpected or incomplete GM1 capture: {capture}")
    return report


def verify_backup_pair(
    verifier: Path,
    program_capture: Path,
    secondary_capture: Path,
    *,
    profile: str = "auto",
) -> dict:
    """Verify matched main + secondary captures against reviewed GM1 0110/0111 profiles."""
    if profile not in ("auto", *GM1_PROFILES):
        raise ValueError(f"Unsupported GM1 profile selector: {profile!r}")
    main_report = _run_capture_verifier(verifier, program_capture, False)
    sec_report = _run_capture_verifier(verifier, secondary_capture, True)
    candidates = [GM1_PROFILES[profile]] if profile in GM1_PROFILES else list(GM1_PROFILES.values())
    for spec in candidates:
        if (main_report["program_sha256"] == spec["program_sha256"]
                and sec_report["program_sha256"] == spec["secondary_sha256"]):
            return {
                "profile": spec["profile"],
                "components": [main_report, sec_report],
            }
    raise ValueError(
        "Capture digests do not match a single reviewed GM1 profile "
        f"(requested={profile}, main={main_report['program_sha256']}, "
        f"secondary={sec_report['program_sha256']})"
    )


def inspect_program_revision(source: Path) -> dict:
    """Identify GM1 internal revision (`0110` vs `0111`) from an 8 KiB window, program, or 32 MiB dump."""
    repeat_path: Path | None = None
    if source.is_dir():
        candidates = [
            source / "result" / "program-window.bin",
            source / "result" / "program-main.bin",
            source / "flash32m.bin",
            source / "program-window.bin",
            source / "program-main.bin",
        ]
        bin_path = next((p for p in candidates if p.is_file()), None)
        if bin_path is None:
            raise FileNotFoundError(f"No program window/main/flash32m binary found under {source}")
        if bin_path.name == "program-window.bin":
            cand_repeat = bin_path.with_name("program-window-repeat.bin")
            if cand_repeat.is_file():
                repeat_path = cand_repeat
    elif source.is_file():
        bin_path = source
    else:
        raise FileNotFoundError(f"Missing program image or capture directory: {source}")

    size = bin_path.stat().st_size
    if size < 0x800:
        raise ValueError(f"{bin_path} too small ({size} B); need at least 2048 B to inspect 0x400..0x800")

    with bin_path.open("rb") as f:
        head = f.read(0x2000)

    repeat_equal: bool | None = None
    if repeat_path is not None:
        repeat_bytes = repeat_path.read_bytes()
        full_bytes = bin_path.read_bytes()
        repeat_equal = full_bytes == repeat_bytes
        if not repeat_equal:
            raise ValueError(
                f"Forward/reverse window mismatch between {bin_path.name} and {repeat_path.name}"
            )

    rev_lo, rev_hi = struct.unpack_from("<HH", head, 0x6A0)
    guard_sha = hashlib.sha256(head[0x400:0x800]).hexdigest()

    matched: dict | None = None
    for spec in GM1_PROFILES.values():
        if (rev_lo, rev_hi) == spec["revision_words"] and guard_sha == spec["guard_page_0x400_sha256"]:
            matched = spec
            break

    return {
        "source": str(bin_path),
        "bytes": size,
        "revision_words": [f"0x{rev_lo:04x}", f"0x{rev_hi:04x}"],
        "guard_page_0x400_sha256": guard_sha,
        "repeat_window_checked": repeat_path is not None,
        "repeat_window_equal": repeat_equal,
        "recognized": matched is not None,
        "profile": matched["profile"] if matched is not None else "unrecognized",
        "expected_digests": (
            {
                "program_sha256": matched["program_sha256"],
                "secondary_sha256": matched["secondary_sha256"],
            }
            if matched is not None
            else None
        ),
    }


def verify_archive_pair(copy1: Path, copy2: Path) -> dict:
    """Verify two independent offline backup archives have identical file trees and SHA-256 digests."""
    if not copy1.is_dir() or not copy2.is_dir():
        raise ValueError("Both archive paths must be existing directories")
    r1, r2 = copy1.resolve(), copy2.resolve()
    if r1 == r2:
        raise ValueError("Archive copies must be two distinct directories")

    def collect(root: Path) -> dict[str, Path]:
        files: dict[str, Path] = {}
        for p in sorted(root.rglob("*")):
            if p.name == ".DS_Store":
                continue
            if p.is_symlink():
                raise ValueError(f"Refusing symlink inside archive: {p}")
            if p.is_file():
                files[p.relative_to(root).as_posix()] = p
        if not files:
            raise ValueError(f"Archive directory contains no files: {root}")
        return files

    f1, f2 = collect(r1), collect(r2)
    only1 = sorted(set(f1) - set(f2))
    only2 = sorted(set(f2) - set(f1))
    if only1 or only2:
        raise ValueError(
            f"Archive file sets differ (only_in_copy1={only1[:5]}, only_in_copy2={only2[:5]})"
        )

    manifest = hashlib.sha256()
    total_bytes = 0
    for rel in sorted(f1):
        d1 = _sha256_path(f1[rel])
        d2 = _sha256_path(f2[rel])
        if d1 != d2:
            raise ValueError(f"Archive SHA-256 mismatch on {rel}: copy1={d1} copy2={d2}")
        sz = f1[rel].stat().st_size
        total_bytes += sz
        manifest.update(f"{d1}  {rel}\n".encode("utf-8"))

    return {
        "copy_1": str(r1),
        "copy_2": str(r2),
        "file_count": len(f1),
        "total_bytes": total_bytes,
        "manifest_sha256": manifest.hexdigest(),
        "verified": True,
    }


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
